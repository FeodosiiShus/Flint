use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn gitea_public_instance_properties() {
    let provider = Gitea::public_instance();
    assert_eq!(provider.name(), "Gitea");
    assert_eq!(
        provider.base_url(),
        Url::parse("https://gitea.com").unwrap()
    );
    assert!(provider.supports_avatars());
    assert_eq!(provider.format_line_number(8), "L8");
    assert_eq!(provider.format_line_numbers(2, 5), "L2-L5");
}

#[test]
fn gitea_new_instance_properties() {
    let provider = Gitea::new(
        "Company Gitea",
        Url::parse("https://gitea.company.com").unwrap(),
    );
    assert_eq!(provider.name(), "Company Gitea");
    assert_eq!(provider.base_url().as_str(), "https://gitea.company.com/");
}

#[test]
fn gitea_from_remote_url_rejects_public_host() {
    assert!(Gitea::from_remote_url("https://gitea.com/owner/repo.git").is_err());
    assert!(Gitea::from_remote_url("git@gitea.com:owner/repo.git").is_err());
}

#[test]
fn gitea_from_remote_url_accepts_self_hosted() {
    let provider = Gitea::from_remote_url("https://gitea.company.com/owner/repo.git").unwrap();
    assert_eq!(provider.name(), "Gitea Self-Hosted");
    assert_eq!(provider.base_url().as_str(), "https://gitea.company.com/");
}

#[test]
fn gitea_from_remote_url_rejects_unrelated_host() {
    assert!(Gitea::from_remote_url("https://git.example.com/owner/repo.git").is_err());
    assert!(Gitea::from_remote_url("https://github.com/owner/repo.git").is_err());
}

macro_rules! gitea_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Gitea::public_instance()
                    .parse_remote_url($url)
                    .expect("expected gitea remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

gitea_parse_cases! {
    gitea_parse_https: ("https://gitea.com/owner/repo.git", "owner", "repo"),
    gitea_parse_https_no_suffix: ("https://gitea.com/owner/repo", "owner", "repo"),
    gitea_parse_ssh: ("git@gitea.com:owner/repo.git", "owner", "repo"),
    gitea_parse_ssh_no_suffix: ("git@gitea.com:owner/repo", "owner", "repo"),
    gitea_parse_trailing_slash: ("https://gitea.com/owner/repo/", "owner", "repo"),
    gitea_parse_extra_segments: ("https://gitea.com/owner/repo/issues/1", "owner", "repo"),
    gitea_parse_repeated_git_suffix: ("https://gitea.com/owner/repo.git.git", "owner", "repo"),
}

#[test]
fn gitea_parse_remote_url_rejects_wrong_host_and_invalid() {
    let provider = Gitea::public_instance();
    assert!(
        provider
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        provider
            .parse_remote_url("https://gitea.company.com/owner/repo.git")
            .is_none()
    );
    assert!(provider.parse_remote_url("not a url").is_none());
    assert!(provider.parse_remote_url("file:///tmp/repo").is_none());
}

#[test]
fn gitea_parse_remote_url_rejects_missing_repo() {
    let provider = Gitea::public_instance();
    assert!(
        provider
            .parse_remote_url("https://gitea.com/owner")
            .is_none()
    );
    assert!(provider.parse_remote_url("https://gitea.com/").is_none());
}

#[test]
fn gitea_build_commit_permalink() {
    let url = Gitea::public_instance().build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(url.as_str(), "https://gitea.com/owner/repo/commit/abc123");
}

#[test]
fn gitea_build_permalink_without_selection() {
    let url = Gitea::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://gitea.com/owner/repo/src/commit/abc/src/lib.rs"
    );
}

#[test]
fn gitea_build_permalink_single_line_selection() {
    let url = Gitea::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitea.com/owner/repo/src/commit/abc/src/lib.rs#L7"
    );
}

#[test]
fn gitea_build_permalink_range_selection() {
    let url = Gitea::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(5..12)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitea.com/owner/repo/src/commit/abc/src/lib.rs#L6-L13"
    );
}

#[test]
fn gitea_build_permalink_encodes_path() {
    let url = Gitea::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitea.com/owner/repo/src/commit/abc/dir/%5Bx%5D%20file.rs#L1"
    );
}

#[test]
fn gitea_default_pr_helpers_are_none() {
    let remote = remote("owner", "repo");
    assert!(
        Gitea::public_instance()
            .build_create_pull_request_url(&remote, "feature")
            .is_none()
    );
    assert!(
        Gitea::public_instance()
            .extract_pull_request(&remote, "Fix (#1)")
            .is_none()
    );
}

#[test]
fn gitea_commit_details_json_parses_author() {
    let body = r#"{"author": {"avatar_url": "https://gitea.com/avatar/a.png"}}"#;
    let details: CommitDetails = serde_json::from_str(body).unwrap();
    assert_eq!(
        details.author.unwrap().avatar_url,
        "https://gitea.com/avatar/a.png"
    );
}

#[test]
fn gitea_commit_details_json_missing_author_is_none() {
    let details: CommitDetails = serde_json::from_str("{}").unwrap();
    assert!(details.author.is_none());
}

#[test]
fn gitea_commit_details_json_rejects_wrong_avatar_type() {
    let body = r#"{"author": {"avatar_url": 42}}"#;
    assert!(serde_json::from_str::<CommitDetails>(body).is_err());
}
