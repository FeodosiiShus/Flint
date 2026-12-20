use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn gitlab_public_instance_properties() {
    let gitlab = Gitlab::public_instance();
    assert_eq!(gitlab.name(), "GitLab");
    assert_eq!(gitlab.base_url(), Url::parse("https://gitlab.com").unwrap());
    assert!(gitlab.supports_avatars());
    assert_eq!(gitlab.format_line_number(5), "L5");
    assert_eq!(gitlab.format_line_numbers(2, 8), "L2-8");
}

#[test]
fn gitlab_new_custom_instance() {
    let gitlab = Gitlab::new(
        "Company GitLab",
        Url::parse("https://gitlab.company.com").unwrap(),
    );
    assert_eq!(gitlab.name(), "Company GitLab");
    assert_eq!(gitlab.base_url().as_str(), "https://gitlab.company.com/");
    assert!(gitlab.supports_avatars());
}

#[test]
fn gitlab_from_remote_url_rejects_public_host() {
    assert!(Gitlab::from_remote_url("https://gitlab.com/owner/repo.git").is_err());
    assert!(Gitlab::from_remote_url("git@gitlab.com:owner/repo.git").is_err());
}

#[test]
fn gitlab_from_remote_url_accepts_self_hosted() {
    let gitlab = Gitlab::from_remote_url("git@gitlab.company.com:owner/repo.git").unwrap();
    assert_eq!(gitlab.name(), "GitLab Self-Hosted");
    assert_eq!(gitlab.base_url().as_str(), "https://gitlab.company.com/");
}

#[test]
fn gitlab_from_remote_url_rejects_unrelated_host() {
    assert!(Gitlab::from_remote_url("https://github.com/owner/repo.git").is_err());
    assert!(Gitlab::from_remote_url("https://git.example.com/owner/repo.git").is_err());
}

macro_rules! gitlab_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Gitlab::public_instance()
                    .parse_remote_url($url)
                    .expect("expected gitlab remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

gitlab_parse_cases! {
    gitlab_parse_https: ("https://gitlab.com/owner/repo.git", "owner", "repo"),
    gitlab_parse_ssh: ("git@gitlab.com:owner/repo.git", "owner", "repo"),
    gitlab_parse_no_suffix: ("https://gitlab.com/owner/repo", "owner", "repo"),
    gitlab_parse_two_subgroups: ("https://gitlab.com/group/subgroup/repo.git", "group/subgroup", "repo"),
    gitlab_parse_three_subgroups: ("https://gitlab.com/a/b/c/repo.git", "a/b/c", "repo"),
    gitlab_parse_ssh_subgroup: ("git@gitlab.com:group/sub/repo.git", "group/sub", "repo"),
    gitlab_parse_username_url: ("https://user@gitlab.com/group/repo.git", "group", "repo"),
    gitlab_parse_repo_git_suffix_repeated: ("https://gitlab.com/owner/repo.git.git", "owner", "repo"),
}

#[test]
fn gitlab_parse_remote_url_rejects_other_hosts_and_invalid() {
    assert!(
        Gitlab::public_instance()
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Gitlab::public_instance()
            .parse_remote_url("https://gitlab.company.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Gitlab::public_instance()
            .parse_remote_url("not a url")
            .is_none()
    );
    assert!(
        Gitlab::public_instance()
            .parse_remote_url("file:///tmp/repo")
            .is_none()
    );
}

#[test]
fn gitlab_build_commit_permalink() {
    let url = Gitlab::public_instance().build_commit_permalink(
        &remote("owner", "repo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/commit/abc123"
    );
}

#[test]
fn gitlab_build_commit_permalink_with_subgroup() {
    let url = Gitlab::public_instance().build_commit_permalink(
        &remote("group/sub", "repo"),
        BuildCommitPermalinkParams { sha: "sha256" },
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/group/sub/repo/-/commit/sha256"
    );
}

#[test]
fn gitlab_build_permalink_without_selection() {
    let url = Gitlab::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/blob/abc/src/lib.rs"
    );
}

#[test]
fn gitlab_build_permalink_markdown_sets_plain_query() {
    let url = Gitlab::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("docs/README.md"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/blob/abc/docs/README.md?plain=1#L1"
    );
}

#[test]
fn gitlab_build_permalink_non_markdown_selection() {
    let url = Gitlab::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(9..20)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/blob/abc/src/lib.rs#L10-21"
    );
}

#[test]
fn gitlab_build_permalink_encodes_special_path() {
    let url = Gitlab::public_instance().build_permalink(
        remote("owner", "repo"),
        BuildPermalinkParams::new("abc", &repo_path("app/[slug]/page.tsx"), Some(2..2)),
    );
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/blob/abc/app/%5Bslug%5D/page.tsx#L3"
    );
}

#[test]
fn gitlab_build_create_pull_request_url() {
    let url = Gitlab::public_instance()
        .build_create_pull_request_url(&remote("owner", "repo"), "feature/x")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://gitlab.com/owner/repo/-/merge_requests/new?merge_request%5Bsource_branch%5D=feature%2Fx"
    );
}

#[test]
fn gitlab_build_create_pull_request_url_encodes_space() {
    let url = Gitlab::public_instance()
        .build_create_pull_request_url(&remote("owner", "repo"), "fix a bug")
        .unwrap();
    assert!(url.as_str().ends_with("=fix%20a%20bug"));
}

#[test]
fn gitlab_build_create_pull_request_url_custom_base() {
    let provider = Gitlab::new("Self", Url::parse("https://gitlab.company.com").unwrap());
    let url = provider
        .build_create_pull_request_url(&remote("team", "project"), "main")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://gitlab.company.com/team/project/-/merge_requests/new?merge_request%5Bsource_branch%5D=main"
    );
}

#[test]
fn gitlab_mr_regex_matches_squash_suffix() {
    let captures = merge_request_number_regex()
        .captures("Fix bug (!456)")
        .unwrap();
    assert_eq!(captures.get(1).unwrap().as_str(), "456");
    assert!(captures.get(2).is_none());
}

#[test]
fn gitlab_mr_regex_matches_see_merge_request() {
    let captures = merge_request_number_regex()
        .captures("Merge branch 'x'\n\nSee merge request group/project!789")
        .unwrap();
    assert!(captures.get(1).is_none());
    assert_eq!(captures.get(2).unwrap().as_str(), "789");
}

#[test]
fn gitlab_mr_regex_rejects_non_suffix_parenthesized_ref() {
    assert!(
        merge_request_number_regex()
            .captures("Fix bug (!123) extra")
            .is_none()
    );
    assert!(
        merge_request_number_regex()
            .captures("Fix bug (!abc)")
            .is_none()
    );
    assert!(
        merge_request_number_regex()
            .captures("See merge request group/project!abc")
            .is_none()
    );
    assert!(
        merge_request_number_regex()
            .captures("See merge request !42")
            .is_none()
    );
}

#[test]
fn gitlab_extract_pull_request_squash() {
    let pr = Gitlab::public_instance()
        .extract_pull_request(&remote("owner", "repo"), "Add feature (!456)")
        .unwrap();
    assert_eq!(pr.number, 456);
    assert_eq!(
        pr.url.as_str(),
        "https://gitlab.com/owner/repo/-/merge_requests/456"
    );
}

#[test]
fn gitlab_extract_pull_request_merge_commit() {
    let message = "Merge branch 'feature' into 'main'\n\nSee merge request team/sub!99";
    let pr = Gitlab::public_instance()
        .extract_pull_request(&remote("team", "project"), message)
        .unwrap();
    assert_eq!(pr.number, 99);
    assert_eq!(
        pr.url.as_str(),
        "https://gitlab.com/team/project/-/merge_requests/99"
    );
}

#[test]
fn gitlab_extract_pull_request_no_match() {
    let message = "Plain commit message without references";
    assert!(
        Gitlab::public_instance()
            .extract_pull_request(&remote("owner", "repo"), message)
            .is_none()
    );
}

#[test]
fn gitlab_extract_pull_request_overflow_number_is_none() {
    let message = "Fix bug (!99999999999999999999)";
    assert!(
        Gitlab::public_instance()
            .extract_pull_request(&remote("owner", "repo"), message)
            .is_none()
    );
}

#[test]
fn gitlab_extract_pull_request_zero_number() {
    let pr = Gitlab::public_instance()
        .extract_pull_request(&remote("owner", "repo"), "Edge (!0)")
        .unwrap();
    assert_eq!(pr.number, 0);
}

#[test]
fn gitlab_extract_pull_request_self_hosted_url() {
    let provider = Gitlab::new("Self", Url::parse("https://gitlab.company.com").unwrap());
    let pr = provider
        .extract_pull_request(&remote("team", "project"), "Fix (!42)")
        .unwrap();
    assert_eq!(
        pr.url.as_str(),
        "https://gitlab.company.com/team/project/-/merge_requests/42"
    );
}

#[test]
fn gitlab_extract_pull_request_subgroup_owner_in_url() {
    let pr = Gitlab::public_instance()
        .extract_pull_request(&remote("group/sub", "project"), "Fix (!7)")
        .unwrap();
    assert_eq!(
        pr.url.as_str(),
        "https://gitlab.com/group/sub/project/-/merge_requests/7"
    );
}

#[test]
fn gitlab_extract_pull_request_prefers_squash_suffix() {
    let pr = Gitlab::public_instance()
        .extract_pull_request(
            &remote("owner", "repo"),
            "Merge\n\nSee merge request other/project!10",
        )
        .unwrap();
    assert_eq!(pr.number, 10);
}

#[test]
fn gitlab_extract_pull_request_multiple_lines_with_suffix() {
    let message = "Subject line\n\nLast line (!55)";
    let pr = Gitlab::public_instance()
        .extract_pull_request(&remote("owner", "repo"), message)
        .unwrap();
    assert_eq!(pr.number, 55);
}
