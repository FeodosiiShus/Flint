use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn tangled_public_instance_properties() {
    let provider = Tangled::public_instance();
    assert_eq!(provider.name(), "Tangled");
    assert_eq!(
        provider.base_url(),
        Url::parse("https://tangled.org").unwrap()
    );
    assert!(!provider.supports_avatars());
    assert_eq!(provider.format_line_number(3), "L3");
    assert_eq!(provider.format_line_numbers(3, 7), "L3-7");
}

#[test]
fn tangled_new_instance_properties() {
    let provider = Tangled::new(
        "Tangled Custom",
        Url::parse("https://tangled.example.com").unwrap(),
    );
    assert_eq!(provider.name(), "Tangled Custom");
    assert_eq!(provider.base_url().as_str(), "https://tangled.example.com/");
}

macro_rules! tangled_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Tangled::public_instance()
                    .parse_remote_url($url)
                    .expect("expected tangled remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

tangled_parse_cases! {
    tangled_parse_ssh_handle: ("git@tangled.org:user.tngl.sh/zed", "user.tngl.sh", "zed"),
    tangled_parse_https_handle: ("https://tangled.org/user.tngl.sh/zed", "user.tngl.sh", "zed"),
    tangled_parse_https_at_handle: ("https://tangled.org/@user.tngl.sh/zed", "user.tngl.sh", "zed"),
    tangled_parse_ssh_did_owner: ("git@tangled.org:did:plc:j5hmlfdrwkvtxm7cjmu7j2is/core", "did:plc:j5hmlfdrwkvtxm7cjmu7j2is", "core"),
    tangled_parse_https_did_owner: ("https://tangled.org/did:plc:j5hmlfdrwkvtxm7cjmu7j2is/core", "did:plc:j5hmlfdrwkvtxm7cjmu7j2is", "core"),
    tangled_parse_https_at_did_owner: ("https://tangled.org/@did:plc:abc/core", "did:plc:abc", "core"),
    tangled_parse_git_suffix_trimmed: ("https://tangled.org/user.tngl.sh/zed.git", "user.tngl.sh", "zed"),
    tangled_parse_repeated_git_suffix: ("https://tangled.org/user.tngl.sh/zed.git.git", "user.tngl.sh", "zed"),
    tangled_parse_trailing_slash: ("https://tangled.org/user.tngl.sh/zed/", "user.tngl.sh", "zed"),
    tangled_parse_extra_segments: ("https://tangled.org/user.tngl.sh/zed/tree/main", "user.tngl.sh", "zed"),
}

#[test]
fn tangled_parse_remote_url_rejects_wrong_host_and_invalid() {
    let provider = Tangled::public_instance();
    assert!(
        provider
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        provider
            .parse_remote_url("https://tangled.example.com/user/repo")
            .is_none()
    );
    assert!(provider.parse_remote_url("not a url").is_none());
    assert!(provider.parse_remote_url("file:///tmp/repo").is_none());
}

#[test]
fn tangled_parse_remote_url_rejects_missing_repo() {
    let provider = Tangled::public_instance();
    assert!(
        provider
            .parse_remote_url("https://tangled.org/user.tngl.sh")
            .is_none()
    );
    assert!(provider.parse_remote_url("https://tangled.org/").is_none());
}

#[test]
fn tangled_join_path_roots_did_owner() {
    let provider = Tangled::public_instance();
    let url = provider.join_path("did:plc:abc123/core/commit/sha");
    assert_eq!(
        url.as_str(),
        "https://tangled.org/did:plc:abc123/core/commit/sha"
    );
    assert_eq!(url.scheme(), "https");
}

#[test]
fn tangled_join_path_roots_handle_owner() {
    let provider = Tangled::public_instance();
    let url = provider.join_path("user.tngl.sh/zed/blob/sha/file.rs");
    assert_eq!(
        url.as_str(),
        "https://tangled.org/user.tngl.sh/zed/blob/sha/file.rs"
    );
}

#[test]
fn tangled_join_path_custom_base() {
    let provider = Tangled::new("Custom", Url::parse("https://tangled.example.com").unwrap());
    let url = provider.join_path("did:plc:abc/core/commit/sha");
    assert_eq!(
        url.as_str(),
        "https://tangled.example.com/did:plc:abc/core/commit/sha"
    );
}

#[test]
fn tangled_build_commit_permalink_handle() {
    let url = Tangled::public_instance().build_commit_permalink(
        &remote("user.tngl.sh", "zed"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/user.tngl.sh/zed/commit/abc123"
    );
}

#[test]
fn tangled_build_commit_permalink_did() {
    let url = Tangled::public_instance().build_commit_permalink(
        &remote("did:plc:abc123", "core"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/did:plc:abc123/core/commit/abc123"
    );
}

#[test]
fn tangled_build_permalink_without_selection() {
    let url = Tangled::public_instance().build_permalink(
        remote("user.tngl.sh", "zed"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/user.tngl.sh/zed/blob/abc/src/lib.rs"
    );
}

#[test]
fn tangled_build_permalink_single_line_selection() {
    let url = Tangled::public_instance().build_permalink(
        remote("user.tngl.sh", "zed"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/user.tngl.sh/zed/blob/abc/src/lib.rs#L7"
    );
}

#[test]
fn tangled_build_permalink_range_selection() {
    let url = Tangled::public_instance().build_permalink(
        remote("user.tngl.sh", "zed"),
        BuildPermalinkParams::new("abc", &repo_path("src/lib.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/user.tngl.sh/zed/blob/abc/src/lib.rs#L24-48"
    );
}

#[test]
fn tangled_build_permalink_did_and_encoded_path() {
    let url = Tangled::public_instance().build_permalink(
        remote("did:plc:abc123", "core"),
        BuildPermalinkParams::new("sha", &repo_path("dir/[x] file.rs"), Some(0..0)),
    );
    assert_eq!(
        url.as_str(),
        "https://tangled.org/did:plc:abc123/core/blob/sha/dir/%5Bx%5D%20file.rs#L1"
    );
}

#[test]
fn tangled_default_pr_helpers_are_none() {
    let remote = remote("user.tngl.sh", "zed");
    assert!(
        Tangled::public_instance()
            .build_create_pull_request_url(&remote, "feature")
            .is_none()
    );
    assert!(
        Tangled::public_instance()
            .extract_pull_request(&remote, "Fix (#1)")
            .is_none()
    );
}
