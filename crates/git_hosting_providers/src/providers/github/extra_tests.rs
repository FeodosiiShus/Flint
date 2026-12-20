use git::repository::repo_path;

use super::*;

macro_rules! normalize_email_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(normalize_author_email($input), $expected);
            }
        )*
    };
}

normalize_email_cases! {
    normalize_email_plain: "user@example.com" => "user@example.com",
    normalize_email_angle_both: "<user@example.com>" => "user@example.com",
    normalize_email_leading_angle_only: "<user@example.com" => "user@example.com",
    normalize_email_trailing_angle_only: "user@example.com>" => "user@example.com",
    normalize_email_empty: "" => "",
    normalize_email_angle_only: "<>" => "",
    normalize_email_internal_angle_preserved: "<a<b>>" => "a<b",
    normalize_email_whitespace_preserved: " <user@example.com> " => " <user@example.com> ",
}

#[test]
fn cdn_avatar_url_plain_email() {
    let url = build_cdn_avatar_url("user@example.com").unwrap();
    assert_eq!(
        url.as_str(),
        "https://avatars.githubusercontent.com/u/e?email=user%40example.com&s=128"
    );
}

#[test]
fn cdn_avatar_url_angle_brackets() {
    let url = build_cdn_avatar_url("<user@example.com>").unwrap();
    assert_eq!(
        url.as_str(),
        "https://avatars.githubusercontent.com/u/e?email=user%40example.com&s=128"
    );
}

#[test]
fn cdn_avatar_url_plus_sign_encoded() {
    let url = build_cdn_avatar_url("user+tag@example.com").unwrap();
    assert!(url.as_str().contains("email=user%2Btag%40example.com"));
}

#[test]
fn cdn_avatar_url_ampersand_encoded() {
    let url = build_cdn_avatar_url("a&b@example.com").unwrap();
    assert!(url.as_str().contains("email=a%26b%40example.com"));
}

#[test]
fn cdn_avatar_url_slash_encoded() {
    let url = build_cdn_avatar_url("a/b@example.com").unwrap();
    assert_eq!(url.query(), Some("email=a%2Fb%40example.com&s=128"));
}

#[test]
fn cdn_avatar_url_space_encoded() {
    let url = build_cdn_avatar_url("a b@example.com").unwrap();
    assert_eq!(url.query(), Some("email=a%20b%40example.com&s=128"));
}

#[test]
fn cdn_avatar_url_unicode_encoded() {
    let url = build_cdn_avatar_url("ü@example.com").unwrap();
    assert_eq!(url.query(), Some("email=%C3%BC%40example.com&s=128"));
}

#[test]
fn cdn_avatar_url_empty_email() {
    let url = build_cdn_avatar_url("").unwrap();
    assert_eq!(
        url.as_str(),
        "https://avatars.githubusercontent.com/u/e?email=&s=128"
    );
}

#[test]
fn author_email_avatar_skips_bot_noreply() {
    for email in [
        "41898282+github-actions[bot]@users.noreply.github.com",
        "<41898282+github-actions[bot]@users.noreply.github.com>",
    ] {
        assert_eq!(build_cdn_avatar_url_for_author_email(email).unwrap(), None);
    }
}

#[test]
fn author_email_avatar_uses_user_noreply() {
    let url = build_cdn_avatar_url_for_author_email("12345+octocat@users.noreply.github.com")
        .unwrap()
        .unwrap();
    assert!(
        url.as_str()
            .contains("12345%2Boctocat%40users.noreply.github.com")
    );
}

#[test]
fn author_email_avatar_uses_regular_email() {
    let url = build_cdn_avatar_url_for_author_email("octocat@github.com")
        .unwrap()
        .unwrap();
    assert_eq!(url.query(), Some("email=octocat%40github.com&s=128"));
}

#[test]
fn pull_request_regex_matches_trailing_number() {
    let captures = pull_request_number_regex()
        .captures("Fix bug (#123)")
        .unwrap();
    assert_eq!(captures.get(1).unwrap().as_str(), "123");
}

#[test]
fn pull_request_regex_rejects_non_trailing_number() {
    assert!(
        pull_request_number_regex()
            .captures("Fix bug (#123) extra")
            .is_none()
    );
    assert!(
        pull_request_number_regex()
            .captures("Fix bug #123")
            .is_none()
    );
}

#[test]
fn github_public_instance_properties() {
    let github = Github::public_instance();
    assert_eq!(github.name(), "GitHub");
    assert_eq!(github.base_url(), Url::parse("https://github.com").unwrap());
    assert!(github.supports_avatars());
    assert_eq!(github.format_line_number(7), "L7");
    assert_eq!(github.format_line_numbers(3, 9), "L3-L9");
}

#[test]
fn github_new_properties() {
    let github = Github::new("Custom", Url::parse("https://custom.example").unwrap());
    assert_eq!(github.name(), "Custom");
    assert_eq!(github.base_url().as_str(), "https://custom.example/");
    assert!(!github.supports_avatars());
}

#[test]
fn github_from_remote_url_rejects_public_host() {
    assert!(Github::from_remote_url("git@github.com:owner/repo.git").is_err());
    assert!(Github::from_remote_url("https://github.com/owner/repo").is_err());
}

#[test]
fn github_from_remote_url_accepts_self_hosted_ssh_and_https() {
    let from_ssh = Github::from_remote_url("git@github.enterprise.com:owner/repo.git").unwrap();
    assert_eq!(from_ssh.name(), "GitHub Self-Hosted");
    assert_eq!(
        from_ssh.base_url().as_str(),
        "https://github.enterprise.com/"
    );
    let from_https = Github::from_remote_url("https://github.enterprise.com/owner/repo").unwrap();
    assert_eq!(
        from_https.base_url().as_str(),
        "https://github.enterprise.com/"
    );
}

#[test]
fn github_from_remote_url_rejects_unrelated_host() {
    assert!(Github::from_remote_url("https://gitlab.com/owner/repo.git").is_err());
    assert!(Github::from_remote_url("https://git.example.com/owner/repo.git").is_err());
}

macro_rules! github_parse_url_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Github::public_instance()
                    .parse_remote_url($url)
                    .expect("expected parsed github remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

github_parse_url_cases! {
    github_parse_https: ("https://github.com/owner/repo.git", "owner", "repo"),
    github_parse_https_no_suffix: ("https://github.com/owner/repo", "owner", "repo"),
    github_parse_ssh: ("git@github.com:owner/repo.git", "owner", "repo"),
    github_parse_scp_username: ("someone@github.com:owner/repo.git", "owner", "repo"),
    github_parse_ssh_with_leading_slash: ("git@github.com:/owner/repo", "owner", "repo"),
    github_parse_double_slash_path: ("https://github.com//owner/repo.git", "owner", "repo"),
    github_parse_trailing_slash: ("https://github.com/owner/repo/", "owner", "repo"),
    github_parse_extra_path_segments: ("https://github.com/owner/repo/tree/main", "owner", "repo"),
    github_parse_repo_with_dot_git_infix: ("https://github.com/owner/repo.git.git", "owner", "repo"),
    github_parse_repo_with_uppercase: ("https://github.com/Owner/Repo", "Owner", "Repo"),
}

#[test]
fn github_parse_remote_url_rejects_wrong_host() {
    assert!(
        Github::public_instance()
            .parse_remote_url("https://gitlab.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Github::public_instance()
            .parse_remote_url("https://github.enterprise.com/owner/repo.git")
            .is_none()
    );
}

#[test]
fn github_parse_remote_url_rejects_incomplete_paths() {
    assert!(
        Github::public_instance()
            .parse_remote_url("https://github.com/")
            .is_none()
    );
    assert!(
        Github::public_instance()
            .parse_remote_url("https://github.com/owner")
            .is_none()
    );
    assert!(
        Github::public_instance()
            .parse_remote_url("not a url")
            .is_none()
    );
}

#[test]
fn github_build_commit_permalink() {
    let remote = ParsedGitRemote {
        owner: "zed-industries".into(),
        repo: "zed".into(),
    };
    let url = Github::public_instance()
        .build_commit_permalink(&remote, BuildCommitPermalinkParams { sha: "abc123" });
    assert_eq!(
        url.as_str(),
        "https://github.com/zed-industries/zed/commit/abc123"
    );
}

#[test]
fn github_build_permalink_without_selection() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let url = Github::public_instance().build_permalink(
        remote,
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://github.com/owner/repo/blob/sha/src/lib.rs"
    );
}

#[test]
fn github_build_permalink_markdown_gets_plain_query() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let url = Github::public_instance().build_permalink(
        remote,
        BuildPermalinkParams::new("sha", &repo_path("README.md"), Some(1..1)),
    );
    assert_eq!(
        url.as_str(),
        "https://github.com/owner/repo/blob/sha/README.md?plain=1#L2"
    );
}

#[test]
fn github_build_permalink_non_markdown_has_no_query() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let url = Github::public_instance().build_permalink(
        remote,
        BuildPermalinkParams::new("sha", &repo_path("src/lib.rs"), Some(4..10)),
    );
    assert_eq!(
        url.as_str(),
        "https://github.com/owner/repo/blob/sha/src/lib.rs#L5-L11"
    );
}

#[test]
fn github_build_permalink_encodes_path_and_selection() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let url = Github::public_instance().build_permalink(
        remote,
        BuildPermalinkParams::new("sha", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://github.com/owner/repo/blob/sha/dir/%5Bx%5D%20file.rs#L1"
    );
}

#[test]
fn github_build_create_pull_request_url_encodes_branch() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let url = Github::public_instance()
        .build_create_pull_request_url(&remote, "feature/a b")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://github.com/owner/repo/pull/new/feature%2Fa%20b"
    );
}

macro_rules! github_pr_cases {
    ($($name:ident: $message:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let remote = ParsedGitRemote {
                    owner: "zed-industries".into(),
                    repo: "zed".into(),
                };
                let actual = Github::public_instance()
                    .extract_pull_request(&remote, $message)
                    .map(|pr| (pr.number, pr.url.to_string()));
                assert_eq!(actual, $expected);
            }
        )*
    };
}

github_pr_cases! {
    github_pr_subject: "Fix bug (#12)" => Some((12, "https://github.com/zed-industries/zed/pull/12".to_string())),
    github_pr_subject_with_body: "Fix bug (#34)\n\nDetails" => Some((34, "https://github.com/zed-industries/zed/pull/34".to_string())),
    github_pr_zero_number: "Fix bug (#0)" => Some((0, "https://github.com/zed-industries/zed/pull/0".to_string())),
    github_pr_mid_line_ignored: "See #56 for details" => None,
    github_pr_non_trailing_ignored: "Fix bug (#56) more" => None,
    github_pr_second_line_ignored: "Subject\n\nBody (#78)" => None,
    github_pr_overflow_number: "Fix bug (#99999999999999999999)" => None,
    github_pr_empty_message: "" => None,
}

#[test]
fn github_extract_pull_request_uses_base_url_path() {
    let provider = Github::new("Self", Url::parse("https://github.example.com").unwrap());
    let remote = ParsedGitRemote {
        owner: "team".into(),
        repo: "project".into(),
    };
    let pr = provider
        .extract_pull_request(&remote, "Merge (#7)")
        .unwrap();
    assert_eq!(pr.number, 7);
    assert_eq!(
        pr.url.as_str(),
        "https://github.example.com/team/project/pull/7"
    );
}
