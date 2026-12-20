use git::repository::repo_path;

use super::*;

fn remote(repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: "".into(),
        repo: repo.into(),
    }
}

#[test]
fn chromium_provider_properties() {
    assert_eq!(Chromium.name(), "Chromium");
    assert_eq!(
        Chromium.base_url(),
        Url::parse("https://chromium.googlesource.com").unwrap()
    );
    assert!(Chromium.supports_avatars());
    assert_eq!(Chromium.format_line_number(7), "7");
    assert_eq!(Chromium.format_line_numbers(3, 9), "3");
    assert_eq!(Chromium.format_line_numbers(10, 20), "10");
}

macro_rules! chromium_parse_cases {
    ($($name:ident: ($url:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Chromium
                    .parse_remote_url($url)
                    .expect("expected chromium remote");
                assert_eq!(&*parsed.owner, "");
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

chromium_parse_cases! {
    chromium_parse_https: ("https://chromium.googlesource.com/chromium/src", "chromium/src"),
    chromium_parse_https_git_suffix: ("https://chromium.googlesource.com/chromium/src.git", "chromium/src"),
    chromium_parse_ssh: ("ssh://git@chromium.googlesource.com/chromium/src.git", "chromium/src"),
    chromium_parse_ssh_plain: ("ssh://git@chromium.googlesource.com/chromium/src", "chromium/src"),
    chromium_parse_nested: ("https://chromium.googlesource.com/a/b/c", "a/b/c"),
    chromium_parse_repeated_git_suffix: ("https://chromium.googlesource.com/chromium/src.git.git", "chromium/src"),
    chromium_parse_single_segment: ("https://chromium.googlesource.com/src", "src"),
    chromium_parse_username_url: ("https://user@chromium.googlesource.com/chromium/src", "chromium/src"),
}

#[test]
fn chromium_parse_remote_url_rejects_other_hosts_and_invalid() {
    assert!(
        Chromium
            .parse_remote_url("https://github.com/chromium/src")
            .is_none()
    );
    assert!(
        Chromium
            .parse_remote_url("https://chromium-review.googlesource.com/chromium/src")
            .is_none()
    );
    assert!(Chromium.parse_remote_url("not a url").is_none());
    assert!(Chromium.parse_remote_url("file:///tmp/repo").is_none());
}

#[test]
fn chromium_parse_remote_url_preserves_trailing_slash_segment() {
    let parsed = Chromium
        .parse_remote_url("https://chromium.googlesource.com/chromium/")
        .unwrap();
    assert_eq!(&*parsed.repo, "chromium/");
}

#[test]
fn chromium_build_commit_permalink() {
    let url = Chromium.build_commit_permalink(
        &remote("chromium/src"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://chromium.googlesource.com/chromium/src/+/abc123"
    );
}

#[test]
fn chromium_build_permalink_without_selection() {
    let url = Chromium.build_permalink(
        remote("chromium/src"),
        BuildPermalinkParams::new("abc", &repo_path("content/browser.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://chromium.googlesource.com/chromium/src/+/abc/content/browser.rs"
    );
}

#[test]
fn chromium_build_permalink_single_line_selection() {
    let url = Chromium.build_permalink(
        remote("chromium/src"),
        BuildPermalinkParams::new("abc", &repo_path("content/browser.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://chromium.googlesource.com/chromium/src/+/abc/content/browser.rs#7"
    );
}

#[test]
fn chromium_build_permalink_range_selection_uses_start_line() {
    let url = Chromium.build_permalink(
        remote("chromium/src"),
        BuildPermalinkParams::new("abc", &repo_path("content/browser.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://chromium.googlesource.com/chromium/src/+/abc/content/browser.rs#24"
    );
}

#[test]
fn chromium_build_permalink_encodes_path() {
    let url = Chromium.build_permalink(
        remote("chromium/src"),
        BuildPermalinkParams::new("abc", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://chromium.googlesource.com/chromium/src/+/abc/dir/%5Bx%5D%20file.rs#1"
    );
}

#[test]
fn chromium_extract_pull_request_matching_repo() {
    let message = "Fix bug\n\nReviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/3310961\n";
    let pr = Chromium
        .extract_pull_request(&remote("chromium/src"), message)
        .unwrap();
    assert_eq!(pr.number, 3310961);
    assert_eq!(
        pr.url.as_str(),
        "https://chromium-review.googlesource.com/c/chromium/src/+/3310961"
    );
}

#[test]
fn chromium_extract_pull_request_single_line() {
    let message = "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/42";
    let pr = Chromium
        .extract_pull_request(&remote("chromium/src"), message)
        .unwrap();
    assert_eq!(pr.number, 42);
}

#[test]
fn chromium_extract_pull_request_repo_mismatch_is_none() {
    let message = "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/42";
    assert!(
        Chromium
            .extract_pull_request(&remote("chromium/dev"), message)
            .is_none()
    );
}

#[test]
fn chromium_extract_pull_request_subpath_repo_mismatch() {
    let message = "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/sub/+/42";
    assert!(
        Chromium
            .extract_pull_request(&remote("chromium/src"), message)
            .is_none()
    );
}

#[test]
fn chromium_extract_pull_request_no_reference_is_none() {
    assert!(
        Chromium
            .extract_pull_request(&remote("chromium/src"), "Plain commit message")
            .is_none()
    );
    assert!(
        Chromium
            .extract_pull_request(
                &remote("chromium/src"),
                "Reviewed-on: https://example.com/+/42"
            )
            .is_none()
    );
}

#[test]
fn chromium_extract_pull_request_zero_and_overflow() {
    let zero = Chromium
        .extract_pull_request(
            &remote("chromium/src"),
            "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/0",
        )
        .unwrap();
    assert_eq!(zero.number, 0);
    assert!(Chromium
        .extract_pull_request(
            &remote("chromium/src"),
            "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/99999999999999999999",
        )
        .is_none());
}

#[test]
fn chromium_extract_pull_request_trailing_path_after_number() {
    let message =
        "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/123/files";
    let pr = Chromium
        .extract_pull_request(&remote("chromium/src"), message)
        .unwrap();
    assert_eq!(pr.number, 123);
    assert_eq!(
        pr.url.as_str(),
        "https://chromium-review.googlesource.com/c/chromium/src/+/123"
    );
}

#[test]
fn chromium_pull_request_regex_captures_repo_and_number() {
    let message = "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/3310961";
    let captures = pull_request_regex().captures(message).unwrap();
    assert_eq!(
        captures.get(1).unwrap().as_str(),
        "https://chromium-review.googlesource.com/c/chromium/src/+/3310961"
    );
    assert_eq!(captures.get(2).unwrap().as_str(), "chromium/src");
    assert_eq!(captures.get(3).unwrap().as_str(), "3310961");
}

#[test]
fn chromium_pull_request_regex_requires_reviewed_on_prefix() {
    assert!(
        pull_request_regex()
            .captures("https://chromium-review.googlesource.com/c/chromium/src/+/1")
            .is_none()
    );
}

#[test]
fn chromium_change_info_json_parses_account_id() {
    let info: ChangeInfo = serde_json::from_str(r#"{"owner":{"_account_id":42}}"#).unwrap();
    assert_eq!(info.owner.id, 42);
}

#[test]
fn chromium_change_info_json_ignores_extra_fields() {
    let info: ChangeInfo = serde_json::from_str(
        r#"{"owner":{"_account_id":9,"name":"Alice"},"status":"NEW","extra":[1,2]}"#,
    )
    .unwrap();
    assert_eq!(info.owner.id, 9);
}

#[test]
fn chromium_change_info_json_rejects_missing_owner() {
    assert!(serde_json::from_str::<ChangeInfo>(r#"{"status":"NEW"}"#).is_err());
}

#[test]
fn chromium_change_info_json_rejects_wrong_id_type() {
    assert!(serde_json::from_str::<ChangeInfo>(r#"{"owner":{"_account_id":"42"}}"#).is_err());
}

#[test]
fn chromium_account_info_json_parses_id() {
    let info: AccountInfo = serde_json::from_str(r#"{"_account_id":7}"#).unwrap();
    assert_eq!(info.id, 7);
}
