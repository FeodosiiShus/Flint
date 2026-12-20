use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn gitee_provider_properties() {
    assert_eq!(Gitee.name(), "Gitee");
    assert_eq!(Gitee.base_url(), Url::parse("https://gitee.com").unwrap());
    assert!(Gitee.supports_avatars());
    assert_eq!(Gitee.format_line_number(9), "L9");
    assert_eq!(Gitee.format_line_numbers(1, 4), "L1-4");
}

macro_rules! gitee_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Gitee
                    .parse_remote_url($url)
                    .expect("expected gitee remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

gitee_parse_cases! {
    gitee_parse_https: ("https://gitee.com/owner/repo.git", "owner", "repo"),
    gitee_parse_https_no_suffix: ("https://gitee.com/owner/repo", "owner", "repo"),
    gitee_parse_ssh: ("git@gitee.com:owner/repo.git", "owner", "repo"),
    gitee_parse_ssh_no_suffix: ("git@gitee.com:owner/repo", "owner", "repo"),
    gitee_parse_trailing_slash: ("https://gitee.com/owner/repo/", "owner", "repo"),
    gitee_parse_extra_segments: ("https://gitee.com/owner/repo/tree/master", "owner", "repo"),
    gitee_parse_repeated_git_suffix: ("https://gitee.com/owner/repo.git.git", "owner", "repo"),
}

#[test]
fn gitee_parse_remote_url_rejects_other_hosts() {
    assert!(
        Gitee
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Gitee
            .parse_remote_url("https://gitlab.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Gitee
            .parse_remote_url("https://gitee.example.com/owner/repo.git")
            .is_none()
    );
    assert!(Gitee.parse_remote_url("not a url").is_none());
}

#[test]
fn gitee_parse_remote_url_rejects_missing_repo() {
    assert!(Gitee.parse_remote_url("https://gitee.com/owner").is_none());
    assert!(Gitee.parse_remote_url("https://gitee.com/").is_none());
}

#[test]
fn gitee_build_commit_permalink() {
    let url = Gitee.build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(url.as_str(), "https://gitee.com/owner/repo/commit/abc123");
}

#[test]
fn gitee_build_permalink_without_selection() {
    let url = Gitee.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://gitee.com/owner/repo/blob/abc/src/lib.rs"
    );
}

#[test]
fn gitee_build_permalink_single_line_selection() {
    let url = Gitee.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(3..3)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitee.com/owner/repo/blob/abc/src/lib.rs#L4"
    );
}

#[test]
fn gitee_build_permalink_range_selection() {
    let url = Gitee.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(10..20)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitee.com/owner/repo/blob/abc/src/lib.rs#L11-21"
    );
}

#[test]
fn gitee_build_permalink_encodes_path() {
    let url = Gitee.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("dir/[x] file.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://gitee.com/owner/repo/blob/abc/dir/%5Bx%5D%20file.rs"
    );
}

#[test]
fn gitee_build_permalink_markdown_has_no_extra_query() {
    let url = Gitee.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("README.md"), None),
    );
    assert_eq!(url.query(), None);
}

#[test]
fn gitee_default_pr_helpers_are_none() {
    let remote = remote("owner", "repo");
    assert!(
        Gitee
            .build_create_pull_request_url(&remote, "feature")
            .is_none()
    );
    assert!(Gitee.extract_pull_request(&remote, "Fix (#1)").is_none());
}

#[test]
fn gitee_commit_details_json_parses_author() {
    let body = r#"{"author": {"avatar_url": "https://gitee.com/avatar/a.png"}}"#;
    let details: CommitDetails = serde_json::from_str(body).unwrap();
    assert_eq!(
        details.author.unwrap().avatar_url,
        "https://gitee.com/avatar/a.png"
    );
}

#[test]
fn gitee_commit_details_json_missing_author_is_none() {
    let details: CommitDetails = serde_json::from_str("{}").unwrap();
    assert!(details.author.is_none());
}

#[test]
fn gitee_commit_details_json_rejects_invalid_avatar() {
    assert!(serde_json::from_str::<CommitDetails>(r#"{"author": {"avatar_url": null}}"#).is_err());
}
