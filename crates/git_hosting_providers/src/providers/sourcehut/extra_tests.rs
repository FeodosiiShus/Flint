use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn sourcehut_public_instance_properties() {
    let provider = SourceHut::public_instance();
    assert_eq!(provider.name(), "SourceHut");
    assert_eq!(
        provider.base_url(),
        Url::parse("https://git.sr.ht").unwrap()
    );
    assert!(!provider.supports_avatars());
    assert_eq!(provider.format_line_number(5), "L5");
    assert_eq!(provider.format_line_numbers(5, 8), "L5-8");
}

#[test]
fn sourcehut_new_instance_properties() {
    let provider = SourceHut::new("Custom Hut", Url::parse("https://hg.example.com").unwrap());
    assert_eq!(provider.name(), "Custom Hut");
    assert_eq!(provider.base_url().as_str(), "https://hg.example.com/");
    assert!(!provider.supports_avatars());
}

#[test]
fn sourcehut_from_remote_url_rejects_public_host() {
    assert!(SourceHut::from_remote_url("https://git.sr.ht/~user/repo").is_err());
    assert!(SourceHut::from_remote_url("git@git.sr.ht:~user/repo").is_err());
}

#[test]
fn sourcehut_from_remote_url_accepts_self_hosted() {
    let provider = SourceHut::from_remote_url("https://sourcehut.example.com/~user/repo").unwrap();
    assert_eq!(provider.name(), "SourceHut Self-Hosted");
    assert_eq!(
        provider.base_url().as_str(),
        "https://sourcehut.example.com/"
    );
}

#[test]
fn sourcehut_from_remote_url_rejects_unrelated_host() {
    assert!(SourceHut::from_remote_url("https://github.com/owner/repo.git").is_err());
    assert!(SourceHut::from_remote_url("https://git.example.com/~user/repo").is_err());
}

macro_rules! sourcehut_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = SourceHut::public_instance()
                    .parse_remote_url($url)
                    .expect("expected sourcehut remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

sourcehut_parse_cases! {
    sourcehut_parse_ssh: ("git@git.sr.ht:~user/repo", "user", "repo"),
    sourcehut_parse_https: ("https://git.sr.ht/~user/repo", "user", "repo"),
    sourcehut_parse_https_git_suffix_preserved: ("https://git.sr.ht/~user/repo.git", "user", "repo.git"),
    sourcehut_parse_ssh_git_suffix_preserved: ("git@git.sr.ht:~user/repo.git", "user", "repo.git"),
    sourcehut_parse_ssh_no_tilde: ("git@git.sr.ht:user/repo", "user", "repo"),
    sourcehut_parse_additional_tilde_trimmed: ("https://git.sr.ht/~~user/repo", "user", "repo"),
    sourcehut_parse_trailing_slash: ("https://git.sr.ht/~user/repo/", "user", "repo"),
    sourcehut_parse_extra_segments: ("https://git.sr.ht/~user/repo/tree/main", "user", "repo"),
    sourcehut_parse_username_url: ("https://someone@git.sr.ht/~user/repo", "user", "repo"),
}

#[test]
fn sourcehut_parse_remote_url_rejects_wrong_host_and_invalid() {
    let provider = SourceHut::public_instance();
    assert!(
        provider
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        provider
            .parse_remote_url("https://sourcehut.example.com/~user/repo")
            .is_none()
    );
    assert!(provider.parse_remote_url("not a url").is_none());
    assert!(provider.parse_remote_url("file:///tmp/repo").is_none());
}

#[test]
fn sourcehut_parse_remote_url_rejects_missing_repo() {
    let provider = SourceHut::public_instance();
    assert!(
        provider
            .parse_remote_url("https://git.sr.ht/~user")
            .is_none()
    );
    assert!(provider.parse_remote_url("https://git.sr.ht/").is_none());
}

#[test]
fn sourcehut_build_commit_permalink() {
    let url = SourceHut::public_instance().build_commit_permalink(
        &remote("user", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(url.as_str(), "https://git.sr.ht/~user/repo/commit/abc123");
}

#[test]
fn sourcehut_build_commit_permalink_preserves_repo_git_suffix() {
    let url = SourceHut::public_instance().build_commit_permalink(
        &remote("user", "repo.git"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://git.sr.ht/~user/repo.git/commit/abc123"
    );
}

#[test]
fn sourcehut_build_permalink_without_selection() {
    let url = SourceHut::public_instance().build_permalink(
        remote("user", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://git.sr.ht/~user/repo/tree/abc/item/src/lib.rs"
    );
}

#[test]
fn sourcehut_build_permalink_single_line_selection() {
    let url = SourceHut::public_instance().build_permalink(
        remote("user", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://git.sr.ht/~user/repo/tree/abc/item/src/lib.rs#L7"
    );
}

#[test]
fn sourcehut_build_permalink_range_selection() {
    let url = SourceHut::public_instance().build_permalink(
        remote("user", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://git.sr.ht/~user/repo/tree/abc/item/src/lib.rs#L24-48"
    );
}

#[test]
fn sourcehut_build_permalink_encodes_path() {
    let url = SourceHut::public_instance().build_permalink(
        remote("user", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://git.sr.ht/~user/repo/tree/abc/item/dir/%5Bx%5D%20file.rs#L1"
    );
}

#[test]
fn sourcehut_default_pr_helpers_are_none() {
    let remote = remote("user", "repo");
    assert!(
        SourceHut::public_instance()
            .build_create_pull_request_url(&remote, "feature")
            .is_none()
    );
    assert!(
        SourceHut::public_instance()
            .extract_pull_request(&remote, "Fix (#1)")
            .is_none()
    );
}
