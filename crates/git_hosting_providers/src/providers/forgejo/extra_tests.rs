use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn forgejo_public_instance_properties() {
    let provider = Forgejo::public_instance();
    assert_eq!(provider.name(), "Codeberg");
    assert_eq!(
        provider.base_url(),
        Url::parse("https://codeberg.org").unwrap()
    );
    assert!(provider.supports_avatars());
    assert_eq!(provider.format_line_number(4), "L4");
    assert_eq!(provider.format_line_numbers(4, 10), "L4-L10");
}

#[test]
fn forgejo_new_instance_properties() {
    let provider = Forgejo::new(
        "My Forgejo",
        Url::parse("https://forgejo.example.com").unwrap(),
    );
    assert_eq!(provider.name(), "My Forgejo");
    assert_eq!(provider.base_url().as_str(), "https://forgejo.example.com/");
    assert!(provider.supports_avatars());
}

#[test]
fn forgejo_from_remote_url_rejects_public_host() {
    assert!(Forgejo::from_remote_url("https://codeberg.org/owner/repo.git").is_err());
    assert!(Forgejo::from_remote_url("git@codeberg.org:owner/repo.git").is_err());
}

#[test]
fn forgejo_from_remote_url_accepts_self_hosted() {
    let provider = Forgejo::from_remote_url("git@forgejo.example.com:owner/repo.git").unwrap();
    assert_eq!(provider.name(), "Forgejo Self-Hosted");
    assert_eq!(provider.base_url().as_str(), "https://forgejo.example.com/");
}

#[test]
fn forgejo_from_remote_url_rejects_unrelated_host() {
    assert!(Forgejo::from_remote_url("https://git.example.com/owner/repo.git").is_err());
    assert!(Forgejo::from_remote_url("https://github.com/owner/repo.git").is_err());
}

macro_rules! forgejo_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Forgejo::public_instance()
                    .parse_remote_url($url)
                    .expect("expected forgejo remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

forgejo_parse_cases! {
    forgejo_parse_https: ("https://codeberg.org/owner/repo.git", "owner", "repo"),
    forgejo_parse_https_no_suffix: ("https://codeberg.org/owner/repo", "owner", "repo"),
    forgejo_parse_ssh: ("git@codeberg.org:owner/repo.git", "owner", "repo"),
    forgejo_parse_ssh_no_suffix: ("git@codeberg.org:owner/repo", "owner", "repo"),
    forgejo_parse_trailing_slash: ("https://codeberg.org/owner/repo/", "owner", "repo"),
    forgejo_parse_extra_segments: ("https://codeberg.org/owner/repo/src/branch/main", "owner", "repo"),
    forgejo_parse_repeated_git_suffix: ("https://codeberg.org/owner/repo.git.git", "owner", "repo"),
}

#[test]
fn forgejo_parse_remote_url_rejects_wrong_host_and_invalid() {
    let provider = Forgejo::public_instance();
    assert!(
        provider
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        provider
            .parse_remote_url("https://forgejo.example.com/owner/repo.git")
            .is_none()
    );
    assert!(provider.parse_remote_url("not a url").is_none());
    assert!(provider.parse_remote_url("file:///tmp/repo").is_none());
}

#[test]
fn forgejo_parse_remote_url_rejects_missing_repo() {
    let provider = Forgejo::public_instance();
    assert!(
        provider
            .parse_remote_url("https://codeberg.org/owner")
            .is_none()
    );
    assert!(provider.parse_remote_url("https://codeberg.org/").is_none());
}

#[test]
fn forgejo_build_commit_permalink() {
    let url = Forgejo::public_instance().build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/commit/abc123"
    );
}

#[test]
fn forgejo_build_permalink_without_selection() {
    let url = Forgejo::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/src/commit/abc/src/lib.rs"
    );
}

#[test]
fn forgejo_build_permalink_single_line_selection() {
    let url = Forgejo::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(2..2)),
    );
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/src/commit/abc/src/lib.rs#L3"
    );
}

#[test]
fn forgejo_build_permalink_range_selection() {
    let url = Forgejo::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(10..20)),
    );
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/src/commit/abc/src/lib.rs#L11-L21"
    );
}

#[test]
fn forgejo_build_permalink_markdown_has_no_plain_query() {
    let url = Forgejo::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("README.md"), None),
    );
    assert_eq!(url.query(), None);
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/src/commit/abc/README.md"
    );
}

#[test]
fn forgejo_build_permalink_encodes_path() {
    let url = Forgejo::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://codeberg.org/owner/repo/src/commit/abc/dir/%5Bx%5D%20file.rs#L1"
    );
}

#[test]
fn forgejo_default_pr_helpers_are_none() {
    let remote = remote("owner", "repo");
    assert!(
        Forgejo::public_instance()
            .build_create_pull_request_url(&remote, "feature")
            .is_none()
    );
    assert!(
        Forgejo::public_instance()
            .extract_pull_request(&remote, "Fix (#1)")
            .is_none()
    );
}

#[test]
fn forgejo_commit_details_json_parses_author() {
    let body = r#"{
        "commit": {"author": {"name": "A", "email": "a@example.com", "date": "2024-01-01"}},
        "author": {"login": "alice", "id": 7, "avatar_url": "https://forgejo.example.com/avatar/a.png"}
    }"#;
    let details: CommitDetails = serde_json::from_str(body).unwrap();
    let author = details.author.unwrap();
    assert_eq!(author.login, "alice");
    assert_eq!(author.id, 7);
    assert_eq!(
        author.avatar_url,
        "https://forgejo.example.com/avatar/a.png"
    );
}

#[test]
fn forgejo_commit_details_json_missing_author_is_none() {
    let body =
        r#"{"commit": {"author": {"name": "A", "email": "a@example.com", "date": "2024-01-01"}}}"#;
    let details: CommitDetails = serde_json::from_str(body).unwrap();
    assert!(details.author.is_none());
}

#[test]
fn forgejo_commit_details_json_rejects_missing_commit() {
    let body = r#"{"author": {"login": "alice", "id": 7, "avatar_url": "u"}}"#;
    assert!(serde_json::from_str::<CommitDetails>(body).is_err());
}

#[test]
fn forgejo_commit_details_json_rejects_wrong_field_types() {
    let body = r#"{
        "commit": {"author": {"name": "A", "email": "a@example.com", "date": "2024-01-01"}},
        "author": {"login": "alice", "id": "seven", "avatar_url": "u"}
    }"#;
    assert!(serde_json::from_str::<CommitDetails>(body).is_err());
}
