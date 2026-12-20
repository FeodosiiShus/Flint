use std::sync::Arc;

use url::Url;

use crate::{BuildPermalinkParams, GitHostingProvider, ParsedGitRemote, PullRequest, RemoteUrl};

use super::*;

const OID_A: &str = "1111111111111111111111111111111111111111";
const OID_B: &str = "2222222222222222222222222222222222222222";
const OID_ZERO: &str = "0000000000000000000000000000000000000000";

fn raw_entry(
    status: &str,
    old_mode: &str,
    new_mode: &str,
    old_oid: &str,
    new_oid: &str,
    path: &str,
) -> String {
    format!(":{old_mode} {new_mode} {old_oid} {new_oid} {status}\0{path}\0")
}

macro_rules! raw_status_cases {
    ($($name:ident: $status:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let input = raw_entry($status, "100644", "100644", OID_A, OID_B, "file.rs");
                let entries = parse_git_diff_raw(&input)
                    .collect::<Result<Vec<_>>>()
                    .unwrap();
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].status, $expected);
                assert_eq!(entries[0].path, "file.rs");
                assert!(entries[0].old_object.is_some());
                assert!(entries[0].new_object.is_some());
            }
        )*
    };
}

raw_status_cases! {
    raw_diff_modified: "M" => StatusCode::Modified,
    raw_diff_type_changed: "T" => StatusCode::TypeChanged,
    raw_diff_added: "A" => StatusCode::Added,
    raw_diff_deleted: "D" => StatusCode::Deleted,
}

#[test]
fn raw_diff_added_has_only_new_object() {
    let input = raw_entry("A", "000000", "100644", OID_ZERO, OID_B, "new.rs");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert!(entries[0].old_object.is_none());
    assert_eq!(entries[0].new_object.unwrap().oid, OID_B);
}

#[test]
fn raw_diff_deleted_has_only_old_object() {
    let input = raw_entry("D", "100644", "000000", OID_A, OID_ZERO, "old.rs");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].old_object.unwrap().oid, OID_A);
    assert!(entries[0].new_object.is_none());
}

#[test]
fn raw_diff_detects_gitlink_old_mode() {
    let input = raw_entry("M", GITLINK_MODE, "100644", OID_A, OID_B, "sub");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        entries[0].old_object.unwrap().kind,
        CommitDiffObjectKind::Gitlink
    );
    assert_eq!(
        entries[0].new_object.unwrap().kind,
        CommitDiffObjectKind::Blob
    );
}

#[test]
fn raw_diff_detects_gitlink_new_mode() {
    let input = raw_entry("M", "100644", GITLINK_MODE, OID_A, OID_B, "sub");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        entries[0].old_object.unwrap().kind,
        CommitDiffObjectKind::Blob
    );
    assert_eq!(
        entries[0].new_object.unwrap().kind,
        CommitDiffObjectKind::Gitlink
    );
}

#[test]
fn raw_diff_detects_both_gitlink_modes() {
    let input = raw_entry("M", GITLINK_MODE, GITLINK_MODE, OID_A, OID_B, "sub");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        entries[0].old_object.unwrap().kind,
        CommitDiffObjectKind::Gitlink
    );
    assert_eq!(
        entries[0].new_object.unwrap().kind,
        CommitDiffObjectKind::Gitlink
    );
}

#[test]
fn raw_diff_treats_oid_with_single_nonzero_digit_as_present() {
    let old_oid = "0000000000000000000000000000000000000001";
    let input = raw_entry("M", "100644", "100644", old_oid, OID_B, "file.rs");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].old_object.unwrap().oid, old_oid);
}

#[test]
fn raw_diff_preserves_path_with_spaces() {
    let input = raw_entry("M", "100644", "100644", OID_A, OID_B, "dir/my file name.rs");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].path, "dir/my file name.rs");
}

#[test]
fn raw_diff_parses_multiple_entries() {
    let input = format!(
        "{}{}",
        raw_entry("M", "100644", "100644", OID_A, OID_B, "a.rs"),
        raw_entry("D", "100644", "000000", OID_A, OID_ZERO, "b.rs")
    );
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].path, "a.rs");
    assert_eq!(entries[1].path, "b.rs");
    assert_eq!(entries[1].status, StatusCode::Deleted);
}

#[test]
fn raw_diff_empty_content_yields_no_entries() {
    let entries = parse_git_diff_raw("").collect::<Result<Vec<_>>>().unwrap();
    assert!(entries.is_empty());
}

#[test]
fn raw_diff_stops_at_empty_metadata() {
    let input = format!(
        "\0{}",
        raw_entry("M", "100644", "100644", OID_A, OID_B, "a.rs")
    );
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert!(entries.is_empty());
}

#[test]
fn raw_diff_missing_path_is_error() {
    let input = format!(":100644 100644 {OID_A} {OID_B} M");
    let error = parse_git_diff_raw(&input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing the path"));
}

#[test]
fn raw_diff_missing_colon_prefix_is_error() {
    let input = format!("100644 100644 {OID_A} {OID_B} M\0file.rs\0");
    let error = parse_git_diff_raw(&input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("':' prefix"));
}

#[test]
fn raw_diff_missing_old_mode_is_error() {
    let input = ":\0file.rs\0";
    let error = parse_git_diff_raw(input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("old mode"));
}

#[test]
fn raw_diff_missing_new_mode_is_error() {
    let input = ":100644\0file.rs\0";
    let error = parse_git_diff_raw(input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("new mode"));
}

#[test]
fn raw_diff_missing_old_oid_is_error() {
    let input = ":100644 100644\0file.rs\0";
    let error = parse_git_diff_raw(input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("old object ID"));
}

#[test]
fn raw_diff_missing_new_oid_is_error() {
    let input = ":100644 100644 1111111111111111111111111111111111111111\0file.rs\0";
    let error = parse_git_diff_raw(input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("new object ID"));
}

#[test]
fn raw_diff_missing_status_is_error() {
    let input = format!(":100644 100644 {OID_A} {OID_B}\0file.rs\0");
    let error = parse_git_diff_raw(&input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing the status"));
}

#[test]
fn raw_diff_rejects_unsupported_rename_status() {
    let input = format!(":100644 100644 {OID_A} {OID_B} R100\0file.rs\0");
    let error = parse_git_diff_raw(&input)
        .next()
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("unsupported raw diff status R100"));
}

#[test]
fn raw_diff_ignores_extra_metadata_fields_after_status() {
    let input = format!(":100644 100644 {OID_A} {OID_B} M extra\0file.rs\0");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].status, StatusCode::Modified);
}

#[test]
fn raw_diff_accepts_tab_separated_metadata_fields() {
    let input = format!(":100644\t100644\t{OID_A}\t{OID_B}\tM\0file.rs\0");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].path, "file.rs");
}

#[test]
fn raw_diff_error_does_not_block_following_entries() {
    let input = format!(
        ":broken\0bad.rs\0{}",
        raw_entry("M", "100644", "100644", OID_A, OID_B, "good.rs")
    );
    let mut iter = parse_git_diff_raw(&input);
    assert!(iter.next().unwrap().is_err());
    assert_eq!(iter.next().unwrap().unwrap().path, "good.rs");
    assert!(iter.next().is_none());
}

#[test]
fn parse_tag_names_empty_output_is_empty() {
    let parsed = parse_tag_names("", &[OID_A.parse().unwrap()]);
    assert!(parsed.is_empty());
}

#[test]
fn parse_tag_names_lightweight_tag_points_at_commit() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_A}\0\0v1.0.0\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert_eq!(parsed.get(&commit), Some(&vec!["v1.0.0".to_string()]));
}

#[test]
fn parse_tag_names_annotated_tag_uses_peeled_commit() {
    let commit: Oid = OID_A.parse().unwrap();
    let tag_object: Oid = OID_B.parse().unwrap();
    let output = format!("{OID_B}\0{OID_A}\0v2.0.0\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert_eq!(parsed.get(&commit), Some(&vec!["v2.0.0".to_string()]));
    assert!(!parsed.contains_key(&tag_object));
}

#[test]
fn parse_tag_names_filters_unrequested_commits() {
    let requested: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_B}\0\0v1.0.0\n");
    let parsed = parse_tag_names(&output, &[requested]);
    assert!(parsed.is_empty());
}

#[test]
fn parse_tag_names_collects_multiple_tags_per_commit() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_A}\0\0v1.0.0\n{OID_A}\0\0v1.0.1\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert_eq!(
        parsed.get(&commit),
        Some(&vec!["v1.0.0".to_string(), "v1.0.1".to_string()])
    );
}

#[test]
fn parse_tag_names_skips_empty_tag_name() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_A}\0\0\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert!(parsed.is_empty());
}

#[test]
fn parse_tag_names_skips_missing_tag_name() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_A}\0\0");
    let parsed = parse_tag_names(&output, &[commit]);
    assert!(parsed.is_empty());
}

#[test]
fn parse_tag_names_skips_invalid_object_sha() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("not-a-sha\0\0v1.0.0\n{OID_A}\0\0v1.0.1\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert_eq!(parsed.get(&commit), Some(&vec!["v1.0.1".to_string()]));
}

#[test]
fn parse_tag_names_skips_invalid_peeled_sha_even_if_object_matches() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("{OID_A}\0invalid\0v1.0.0\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert!(parsed.is_empty());
}

#[test]
fn parse_tag_names_skips_blank_lines() {
    let commit: Oid = OID_A.parse().unwrap();
    let output = format!("\n{OID_A}\0\0v1.0.0\n\n");
    let parsed = parse_tag_names(&output, &[commit]);
    assert_eq!(parsed.len(), 1);
}

struct FakeProvider;

impl GitHostingProvider for FakeProvider {
    fn name(&self) -> String {
        "Fake".to_string()
    }

    fn base_url(&self) -> Url {
        Url::parse("https://fake.example").unwrap()
    }

    fn build_commit_permalink(
        &self,
        remote: &ParsedGitRemote,
        params: crate::BuildCommitPermalinkParams,
    ) -> Url {
        Url::parse(&format!(
            "https://fake.example/{}/{}/commit/{}",
            remote.owner, remote.repo, params.sha
        ))
        .unwrap()
    }

    fn build_permalink(&self, remote: ParsedGitRemote, params: BuildPermalinkParams) -> Url {
        Url::parse(&format!(
            "https://fake.example/{}/{}/blob/{}/{}",
            remote.owner, remote.repo, params.sha, params.path
        ))
        .unwrap()
    }

    fn supports_avatars(&self) -> bool {
        false
    }

    fn format_line_number(&self, line: u32) -> String {
        format!("L{line}")
    }

    fn format_line_numbers(&self, start_line: u32, end_line: u32) -> String {
        format!("L{start_line}-L{end_line}")
    }

    fn parse_remote_url(&self, url: &str) -> Option<ParsedGitRemote> {
        if !url.starts_with("fake://") {
            return None;
        }
        let rest = url.strip_prefix("fake://")?;
        let (owner, repo) = rest.split_once('/')?;
        Some(ParsedGitRemote {
            owner: owner.into(),
            repo: repo.into(),
        })
    }

    fn extract_pull_request(&self, remote: &ParsedGitRemote, message: &str) -> Option<PullRequest> {
        if !message.contains("!42") {
            return None;
        }
        Some(PullRequest {
            number: 42,
            url: Url::parse(&format!(
                "https://fake.example/{}/{}/pull/42",
                remote.owner, remote.repo
            ))
            .unwrap(),
        })
    }
}

fn registry_with_fake() -> Arc<GitHostingProviderRegistry> {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    registry.register_hosting_provider(Arc::new(FakeProvider));
    registry
}

#[test]
fn parsed_commit_message_without_registry_keeps_message_only() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "hello world".to_string(),
        Some("fake://owner/repo"),
        None,
    );
    assert_eq!(parsed.message.as_str(), "hello world");
    assert!(parsed.permalink.is_none());
    assert!(parsed.pull_request.is_none());
    assert!(parsed.remote.is_none());
}

#[test]
fn parsed_commit_message_without_remote_url_keeps_message_only() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "hello".to_string(),
        None,
        Some(registry_with_fake()),
    );
    assert_eq!(parsed.message.as_str(), "hello");
    assert!(parsed.permalink.is_none());
    assert!(parsed.remote.is_none());
}

#[test]
fn parsed_commit_message_with_unrecognized_remote_url_keeps_message_only() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "hello".to_string(),
        Some("https://unknown.example/owner/repo"),
        Some(registry_with_fake()),
    );
    assert!(parsed.permalink.is_none());
    assert!(parsed.remote.is_none());
}

#[test]
fn parsed_commit_message_builds_permalink_and_remote() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "fix bug".to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    assert_eq!(parsed.message.as_str(), "fix bug");
    assert_eq!(
        parsed.permalink.unwrap().as_str(),
        format!("https://fake.example/owner/repo/commit/{OID_A}")
    );
    let remote = parsed.remote.unwrap();
    assert_eq!(remote.host.name(), "Fake");
    assert_eq!(remote.owner.as_str(), "owner");
    assert_eq!(remote.repo.as_str(), "repo");
}

#[test]
fn parsed_commit_message_extracts_pull_request_from_message() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "fix bug (!42)".to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    let pull_request = parsed.pull_request.unwrap();
    assert_eq!(pull_request.number, 42);
    assert_eq!(
        pull_request.url.as_str(),
        "https://fake.example/owner/repo/pull/42"
    );
}

#[test]
fn parsed_commit_message_without_pr_reference_has_no_pull_request() {
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        "plain message".to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    assert!(parsed.pull_request.is_none());
    assert!(parsed.remote.is_some());
}

#[test]
fn remote_url_trait_implementation_is_used_by_fake_provider() {
    let remote = FakeProvider
        .parse_remote_url("fake://team/project")
        .unwrap();
    assert_eq!(&*remote.owner, "team");
    assert_eq!(&*remote.repo, "project");
    assert!(
        FakeProvider
            .parse_remote_url("https://fake.example/team/project")
            .is_none()
    );
}

#[test]
fn remote_url_wrapper_parses_scp_like_url_for_fake_provider() {
    let url: RemoteUrl = "git@github.com:owner/repo.git".parse().unwrap();
    assert_eq!(url.host_str(), Some("github.com"));
}

#[test]
fn parsed_commit_message_keeps_multiline_message() {
    let message = "subject\n\nbody line 1\nbody line 2";
    let parsed = ParsedCommitMessage::parse(
        OID_A.to_string(),
        message.to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    assert_eq!(parsed.message.as_str(), message);
}

#[test]
fn parsed_commit_message_with_empty_sha_still_builds_permalink() {
    let parsed = ParsedCommitMessage::parse(
        String::new(),
        "message".to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    assert_eq!(
        parsed.permalink.unwrap().as_str(),
        "https://fake.example/owner/repo/commit/"
    );
}

#[test]
fn parsed_commit_message_default_is_empty() {
    let parsed = ParsedCommitMessage::default();
    assert!(parsed.message.is_empty());
    assert!(parsed.permalink.is_none());
    assert!(parsed.pull_request.is_none());
    assert!(parsed.remote.is_none());
}

#[test]
fn parsed_commit_message_with_sha256_sha_builds_permalink() {
    let sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let parsed = ParsedCommitMessage::parse(
        sha.to_string(),
        "message".to_string(),
        Some("fake://owner/repo"),
        Some(registry_with_fake()),
    );
    assert!(parsed.permalink.unwrap().as_str().ends_with(sha));
}

#[test]
fn raw_diff_old_and_new_oids_are_trimmed_of_no_whitespace() {
    let input = raw_entry("M", "100644", "100644", OID_A, OID_B, "file.rs");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert_eq!(entries[0].old_object.unwrap().oid, OID_A);
    assert_eq!(entries[0].new_object.unwrap().oid, OID_B);
}

#[test]
fn raw_diff_all_zero_sha256_oid_is_treated_as_absent() {
    let zero256 = "0".repeat(64);
    let new256 = "a".repeat(64);
    let input = format!(":000000 100644 {zero256} {new256} A\0file.rs\0");
    let entries = parse_git_diff_raw(&input)
        .collect::<Result<Vec<_>>>()
        .unwrap();
    assert!(entries[0].old_object.is_none());
    assert_eq!(entries[0].new_object.unwrap().oid, new256);
}
