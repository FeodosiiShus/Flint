use git::repository::repo_path;

use super::*;

fn remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

#[test]
fn azure_provider_properties() {
    assert_eq!(Azure.name(), "Azure DevOps");
    assert_eq!(
        Azure.base_url(),
        Url::parse("https://dev.azure.com").unwrap()
    );
    assert!(!Azure.supports_avatars());
}

#[test]
fn azure_format_line_number() {
    assert_eq!(
        Azure.format_line_number(7),
        "line=7&lineEnd=7&lineStartColumn=1&lineEndColumn=1"
    );
}

#[test]
fn azure_format_line_numbers() {
    assert_eq!(
        Azure.format_line_numbers(3, 9),
        "line=3&lineEnd=9&lineStartColumn=1&lineEndColumn=1"
    );
}

macro_rules! azure_parse_cases {
    ($($name:ident: ($url:expr, $owner:expr, $repo:expr)),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let parsed = Azure
                    .parse_remote_url($url)
                    .expect("expected azure remote");
                assert_eq!(&*parsed.owner, $owner);
                assert_eq!(&*parsed.repo, $repo);
            }
        )*
    };
}

azure_parse_cases! {
    azure_parse_dev_azure_https: ("https://dev.azure.com/myorg/myproject/_git/myrepo", "myorg/myproject", "myrepo"),
    azure_parse_dev_azure_https_suffix: ("https://dev.azure.com/myorg/myproject/_git/myrepo.git", "myorg/myproject", "myrepo"),
    azure_parse_dev_azure_username: ("https://myorg@dev.azure.com/myorg/myproject/_git/myrepo", "myorg/myproject", "myrepo"),
    azure_parse_ssh_dev_azure: ("git@ssh.dev.azure.com:v3/myorg/myproject/myrepo", "myorg/myproject", "myrepo"),
    azure_parse_ssh_dev_azure_suffix: ("git@ssh.dev.azure.com:v3/myorg/myproject/myrepo.git", "myorg/myproject", "myrepo"),
    azure_parse_visualstudio: ("https://myorg.visualstudio.com/myproject/_git/myrepo", "myorg/myproject", "myrepo"),
    azure_parse_visualstudio_suffix: ("https://myorg.visualstudio.com/myproject/_git/myrepo.git", "myorg/myproject", "myrepo"),
    azure_parse_visualstudio_default_collection: ("https://myorg.visualstudio.com/DefaultCollection/myproject/_git/myrepo", "myorg/myproject", "myrepo"),
    azure_parse_visualstudio_default_collection_suffix: ("https://myorg.visualstudio.com/DefaultCollection/myproject/_git/myrepo.git", "myorg/myproject", "myrepo"),
}

#[test]
fn azure_parse_remote_url_rejects_other_hosts() {
    assert!(
        Azure
            .parse_remote_url("https://github.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Azure
            .parse_remote_url("https://gitlab.com/owner/repo.git")
            .is_none()
    );
    assert!(
        Azure
            .parse_remote_url("https://azure.example.com/org/project/_git/repo")
            .is_none()
    );
}

#[test]
fn azure_parse_remote_url_rejects_invalid_or_incomplete_paths() {
    assert!(Azure.parse_remote_url("not a url").is_none());
    assert!(Azure.parse_remote_url("file:///tmp/repo").is_none());
    assert!(
        Azure
            .parse_remote_url("https://dev.azure.com/myorg")
            .is_none()
    );
    assert!(
        Azure
            .parse_remote_url("https://dev.azure.com/myorg/myproject/_git")
            .is_none()
    );
    assert!(
        Azure
            .parse_remote_url("git@ssh.dev.azure.com:v3/myorg/myproject")
            .is_none()
    );
    assert!(
        Azure
            .parse_remote_url("https://myorg.visualstudio.com/DefaultCollection")
            .is_none()
    );
}

#[test]
fn azure_build_commit_permalink() {
    let url = Azure.build_commit_permalink(
        &remote("myorg/myproject", "myrepo"),
        BuildCommitPermalinkParams { sha: "abc123" },
    );
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo/commit/abc123"
    );
    assert_eq!(url.query(), None);
}

#[test]
fn azure_build_permalink_without_selection() {
    let url = Azure.build_permalink(
        remote("myorg/myproject", "myrepo"),
        BuildPermalinkParams::new("abc123", &repo_path("src/main.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo?path=/src/main.rs&version=GCabc123"
    );
}

#[test]
fn azure_build_permalink_with_single_line_selection() {
    let url = Azure.build_permalink(
        remote("myorg/myproject", "myrepo"),
        BuildPermalinkParams::new("abc123", &repo_path("src/main.rs"), Some(6..6)),
    );
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo?path=/src/main.rs&version=GCabc123&line=7&lineEnd=7&lineStartColumn=1&lineEndColumn=1"
    );
}

#[test]
fn azure_build_permalink_with_multi_line_selection() {
    let url = Azure.build_permalink(
        remote("myorg/myproject", "myrepo"),
        BuildPermalinkParams::new("abc123", &repo_path("src/main.rs"), Some(23..47)),
    );
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo?path=/src/main.rs&version=GCabc123&line=24&lineEnd=48&lineStartColumn=1&lineEndColumn=1"
    );
}

#[test]
fn azure_build_permalink_encodes_path_components() {
    let url = Azure.build_permalink(
        remote("org/project", "repo"),
        BuildPermalinkParams::new("sha", &repo_path("dir/[x] file.rs"), None),
    );
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/org/project/_git/repo?path=/dir/%5Bx%5D%20file.rs&version=GCsha"
    );
}

#[test]
fn azure_build_create_pull_request_url() {
    let url = Azure
        .build_create_pull_request_url(&remote("myorg/myproject", "myrepo"), "feature/my-branch")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo/pullrequestcreate?sourceRef=feature%2Fmy-branch"
    );
}

#[test]
fn azure_build_create_pull_request_url_encodes_space() {
    let url = Azure
        .build_create_pull_request_url(&remote("org/project", "repo"), "fix a bug")
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://dev.azure.com/org/project/_git/repo/pullrequestcreate?sourceRef=fix%20a%20bug"
    );
}

#[test]
fn azure_extract_pull_request_valid() {
    let pr = Azure
        .extract_pull_request(
            &remote("myorg/myproject", "myrepo"),
            "Merged PR 123: Add feature",
        )
        .unwrap();
    assert_eq!(pr.number, 123);
    assert_eq!(
        pr.url.as_str(),
        "https://dev.azure.com/myorg/myproject/_git/myrepo/pullrequest/123"
    );
}

#[test]
fn azure_extract_pull_request_multiline_subject_first_line() {
    let pr = Azure
        .extract_pull_request(
            &remote("org/project", "repo"),
            "Merged PR 456: Fix bug\n\nMore details",
        )
        .unwrap();
    assert_eq!(pr.number, 456);
}

#[test]
fn azure_extract_pull_request_ignores_later_lines_and_leading_space() {
    let remote = remote("org/project", "repo");
    assert!(
        Azure
            .extract_pull_request(&remote, "Details\n\nMerged PR 12: later")
            .is_none()
    );
    assert!(
        Azure
            .extract_pull_request(&remote, " Merged PR 12: indented")
            .is_none()
    );
}

#[test]
fn azure_extract_pull_request_rejects_malformed_prefix() {
    let remote = remote("org/project", "repo");
    assert!(
        Azure
            .extract_pull_request(&remote, "Merged PR abc: nope")
            .is_none()
    );
    assert!(
        Azure
            .extract_pull_request(&remote, "Merged PR 12")
            .is_none()
    );
    assert!(
        Azure
            .extract_pull_request(&remote, "Merged PR 12 extra: nope")
            .is_none()
    );
    assert!(
        Azure
            .extract_pull_request(&remote, "No pull request here")
            .is_none()
    );
}

#[test]
fn azure_extract_pull_request_zero_and_overflow() {
    let remote = remote("org/project", "repo");
    let zero = Azure
        .extract_pull_request(&remote, "Merged PR 0: Edge")
        .unwrap();
    assert_eq!(zero.number, 0);
    assert!(
        Azure
            .extract_pull_request(&remote, "Merged PR 99999999999999999999: Too big")
            .is_none()
    );
}
