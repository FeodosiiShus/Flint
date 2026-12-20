use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn bitbucket_public_instance_properties() {
    let bitbucket = Bitbucket::public_instance();
    assert_eq!(bitbucket.name(), "Bitbucket");
    assert_eq!(
        bitbucket.base_url(),
        Url::parse("https://bitbucket.org").unwrap()
    );
    assert!(bitbucket.supports_avatars());
    assert!(!bitbucket.is_self_hosted());
    assert_eq!(bitbucket.format_line_number(7), "lines-7");
    assert_eq!(bitbucket.format_line_numbers(3, 9), "lines-3:9");
}

#[test]
fn bitbucket_custom_base_is_self_hosted() {
    let bitbucket = Bitbucket::new(
        "Company",
        Url::parse("https://bitbucket.company.com").unwrap(),
    );
    assert_eq!(bitbucket.name(), "Company");
    assert!(bitbucket.is_self_hosted());
    assert_eq!(bitbucket.format_line_number(7), "7");
    assert_eq!(bitbucket.format_line_numbers(3, 9), "3-9");
}

#[test]
fn bitbucket_from_remote_url_rejects_public_host() {
    assert!(Bitbucket::from_remote_url("git@bitbucket.org:owner/repo.git").is_err());
    assert!(Bitbucket::from_remote_url("https://bitbucket.org/owner/repo").is_err());
}

#[test]
fn bitbucket_from_remote_url_accepts_self_hosted() {
    let bitbucket = Bitbucket::from_remote_url("git@bitbucket.company.com:owner/repo.git").unwrap();
    assert_eq!(bitbucket.name(), "BitBucket Self-Hosted");
    assert_eq!(
        bitbucket.base_url().as_str(),
        "https://bitbucket.company.com/"
    );
    assert!(bitbucket.is_self_hosted());
}

#[test]
fn bitbucket_from_remote_url_rejects_unrelated_host() {
    assert!(Bitbucket::from_remote_url("https://github.com/owner/repo.git").is_err());
    assert!(Bitbucket::from_remote_url("https://git.example.com/owner/repo.git").is_err());
}

macro_rules! bitbucket_parse_cases {
    ($($name:ident: ($provider:expr, $url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = $provider
                    .parse_remote_url($url)
                    .expect("expected bitbucket remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

bitbucket_parse_cases! {
    bitbucket_parse_https: (Bitbucket::public_instance(), "https://bitbucket.org/owner/repo.git", "owner", "repo"),
    bitbucket_parse_ssh: (Bitbucket::public_instance(), "git@bitbucket.org:owner/repo.git", "owner", "repo"),
    bitbucket_parse_https_username: (Bitbucket::public_instance(), "https://user@bitbucket.org/owner/repo.git", "owner", "repo"),
    bitbucket_parse_no_suffix: (Bitbucket::public_instance(), "https://bitbucket.org/owner/repo", "owner", "repo"),
    bitbucket_parse_multi_segment_owner: (Bitbucket::public_instance(), "https://bitbucket.org/team/sub/repo.git", "team/sub", "repo"),
    bitbucket_parse_self_hosted_scm_prefix: (Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap(), "https://bitbucket.company.com/scm/owner/repo.git", "owner", "repo"),
    bitbucket_parse_self_hosted_scm_only_owner: (Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap(), "https://bitbucket.company.com/scm/repo.git", "scm", "repo"),
    bitbucket_parse_self_hosted_ssh: (Bitbucket::from_remote_url("git@bitbucket.company.com:owner/repo.git").unwrap(), "git@bitbucket.company.com:owner/repo.git", "owner", "repo"),
    bitbucket_parse_repo_git_suffix_repeated: (Bitbucket::public_instance(), "https://bitbucket.org/owner/repo.git.git", "owner", "repo"),
}

#[test]
fn bitbucket_parse_remote_url_rejects_wrong_host() {
    assert!(
        Bitbucket::public_instance()
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Bitbucket::public_instance()
            .parse_remote_url("https://bitbucket.company.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Bitbucket::public_instance()
            .parse_remote_url("not a url")
            .is_none()
    );
}

#[test]
fn bitbucket_parse_remote_url_rejects_root_file_url() {
    assert!(
        Bitbucket::public_instance()
            .parse_remote_url("file:///tmp/repo")
            .is_none()
    );
}

#[test]
fn bitbucket_build_commit_permalink_cloud() {
    let url = Bitbucket::public_instance().build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/commits/abc123"
    );
}

#[test]
fn bitbucket_build_commit_permalink_self_hosted() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let url = provider.build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/commits/abc123"
    );
}

#[test]
fn bitbucket_build_permalink_cloud_without_selection() {
    let url = Bitbucket::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/src/sha/src/lib.rs"
    );
}

#[test]
fn bitbucket_build_permalink_cloud_single_line() {
    let url = Bitbucket::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/src/sha/src/lib.rs#lines-7"
    );
}

#[test]
fn bitbucket_build_permalink_cloud_range() {
    let url = Bitbucket::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/src/sha/src/lib.rs#lines-24:48"
    );
}

#[test]
fn bitbucket_build_permalink_self_hosted_without_selection() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let url = provider.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/browse/src/lib.rs?at=sha"
    );
}

#[test]
fn bitbucket_build_permalink_self_hosted_single_line() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let url = provider.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/browse/src/lib.rs?at=sha#7"
    );
}

#[test]
fn bitbucket_build_permalink_self_hosted_range() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let url = provider.build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/browse/src/lib.rs?at=sha#24-48"
    );
}

#[test]
fn bitbucket_build_permalink_encodes_path() {
    let url = Bitbucket::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("app/[slug]/page.tsx"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/src/sha/app/%5Bslug%5D/page.tsx"
    );
}

#[test]
fn bitbucket_build_create_pr_url_cloud() {
    let url = Bitbucket::public_instance()
        .build_create_pull_request_url(&remote("owner", "repo"), "feature/a b")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://bitbucket.org/owner/repo/pull-requests/new?source=feature%2Fa%20b"
    );
}

#[test]
fn bitbucket_build_create_pr_url_self_hosted() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let url = provider
        .build_create_pull_request_url(&remote("owner", "repo"), "feature/a b")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/compare/commits?sourceBranch=refs%2Fheads%2Ffeature%2Fa%20b"
    );
}

#[test]
fn bitbucket_extract_pr_cloud() {
    let pr = Bitbucket::public_instance()
        .extract_pull_request(
            &remote("owner", "repo"),
            "Merged in feature (pull request #123)\n\nDetails",
        )
        .unwrap();
    assert_eq!(pr.number, 123);
    assert_eq!(
        pr.url.as_str(),
        "https://bitbucket.org/owner/repo/pull-requests/123"
    );
}

#[test]
fn bitbucket_extract_pr_self_hosted() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let pr = provider
        .extract_pull_request(&remote("owner", "repo"), "Merged (pull request #7)")
        .unwrap();
    assert_eq!(pr.number, 7);
    assert_eq!(
        pr.url.as_str(),
        "https://bitbucket.company.com/projects/owner/repos/repo/pull-requests/7"
    );
}

#[test]
fn bitbucket_extract_pr_mid_line() {
    let pr = Bitbucket::public_instance()
        .extract_pull_request(
            &remote("owner", "repo"),
            "Merge feature (pull request #55) into main",
        )
        .unwrap();
    assert_eq!(pr.number, 55);
}

#[test]
fn bitbucket_extract_pr_only_first_line() {
    let message = "Merge branch\n\n(pull request #9)";
    assert!(
        Bitbucket::public_instance()
            .extract_pull_request(&remote("owner", "repo"), message)
            .is_none()
    );
}

#[test]
fn bitbucket_extract_pr_no_reference() {
    assert!(
        Bitbucket::public_instance()
            .extract_pull_request(&remote("owner", "repo"), "Plain commit message")
            .is_none()
    );
}

#[test]
fn bitbucket_extract_pr_overflow_number() {
    assert!(
        Bitbucket::public_instance()
            .extract_pull_request(
                &remote("owner", "repo"),
                "Merge (pull request #99999999999999999999)"
            )
            .is_none()
    );
}

#[test]
fn bitbucket_extract_pr_zero_number() {
    let pr = Bitbucket::public_instance()
        .extract_pull_request(&remote("owner", "repo"), "Merge (pull request #0)")
        .unwrap();
    assert_eq!(pr.number, 0);
}

#[test]
fn bitbucket_self_hosted_double_scm_prefix_keeps_second_segment() {
    let provider =
        Bitbucket::from_remote_url("https://bitbucket.company.com/owner/repo.git").unwrap();
    let parsed = provider
        .parse_remote_url("https://bitbucket.company.com/scm/scm/repo.git")
        .unwrap();
    assert_eq!(&*parsed.owner, "scm");
    assert_eq!(&*parsed.repo, "repo");
}
