//! Cases that hold for every hosting provider, as one table per thing a user gets from a
//! provider. The provider modules test their own usual remotes and permalinks.

use std::sync::{Arc, Mutex};

use git::commit::ParsedCommitMessage;
use git::repository::repo_path;
use git::{
    BuildCommitPermalinkParams, BuildPermalinkParams, GitHostingProvider,
    GitHostingProviderRegistry, ParsedGitRemote,
};
use pretty_assertions::assert_eq;
use url::Url;

use super::*;

fn provider(kind: &str) -> Box<dyn GitHostingProvider + Send + Sync> {
    let url = |url: &str| Url::parse(url).unwrap();
    match kind {
        "azure" => Box::new(Azure),
        "bitbucket" => Box::new(Bitbucket::public_instance()),
        "bitbucket self-hosted" => {
            Box::new(Bitbucket::new("Company", url("https://bitbucket.company.com")).unwrap())
        }
        "chromium" => Box::new(Chromium),
        "forgejo" => Box::new(Forgejo::public_instance()),
        "gitea" => Box::new(Gitea::public_instance()),
        "gitee" => Box::new(Gitee),
        "github" => Box::new(Github::public_instance()),
        "github self-hosted" => {
            Box::new(Github::new("Self", url("https://github.example.com")).unwrap())
        }
        "gitlab" => Box::new(Gitlab::public_instance()),
        "sourcehut" => Box::new(SourceHut::public_instance()),
        "tangled" => Box::new(Tangled::public_instance()),
        "tangled self-hosted" => {
            Box::new(Tangled::new("Custom", url("https://tangled.example.com")).unwrap())
        }
        _ => panic!("no provider called {kind}"),
    }
}

fn parsed_remote(owner: &str, repo: &str) -> ParsedGitRemote {
    ParsedGitRemote {
        owner: owner.into(),
        repo: repo.into(),
    }
}

/// Provider, owner, repository, commit page, page of lines 3 to 9 of a Markdown file whose name
/// needs escaping.
const WEB_PAGES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "azure",
        "org/project",
        "repo",
        "https://dev.azure.com/org/project/_git/repo/commit/abc123",
        "https://dev.azure.com/org/project/_git/repo?path=/docs/%5Bx%5D%20y.md&version=GCabc123&line=3&lineEnd=9&lineStartColumn=1&lineEndColumn=1",
    ),
    (
        "bitbucket",
        "owner",
        "repo",
        "https://bitbucket.org/owner/repo/commits/abc123",
        "https://bitbucket.org/owner/repo/src/abc123/docs/%5Bx%5D%20y.md#lines-3:9",
    ),
    (
        "bitbucket self-hosted",
        "owner",
        "repo",
        "https://bitbucket.company.com/projects/owner/repos/repo/commits/abc123",
        "https://bitbucket.company.com/projects/owner/repos/repo/browse/docs/%5Bx%5D%20y.md?at=abc123#3-9",
    ),
    (
        "chromium",
        "",
        "chromium/src",
        "https://chromium.googlesource.com/chromium/src/+/abc123",
        "https://chromium.googlesource.com/chromium/src/+/abc123/docs/%5Bx%5D%20y.md#3",
    ),
    (
        "forgejo",
        "owner",
        "repo",
        "https://codeberg.org/owner/repo/commit/abc123",
        "https://codeberg.org/owner/repo/src/commit/abc123/docs/%5Bx%5D%20y.md#L3-L9",
    ),
    (
        "gitea",
        "owner",
        "repo",
        "https://gitea.com/owner/repo/commit/abc123",
        "https://gitea.com/owner/repo/src/commit/abc123/docs/%5Bx%5D%20y.md#L3-L9",
    ),
    (
        "gitee",
        "owner",
        "repo",
        "https://gitee.com/owner/repo/commit/abc123",
        "https://gitee.com/owner/repo/blob/abc123/docs/%5Bx%5D%20y.md#L3-9",
    ),
    (
        "github",
        "owner",
        "repo",
        "https://github.com/owner/repo/commit/abc123",
        "https://github.com/owner/repo/blob/abc123/docs/%5Bx%5D%20y.md?plain=1#L3-L9",
    ),
    (
        "gitlab",
        "group/sub",
        "repo",
        "https://gitlab.com/group/sub/repo/-/commit/abc123",
        "https://gitlab.com/group/sub/repo/-/blob/abc123/docs/%5Bx%5D%20y.md?plain=1#L3-9",
    ),
    (
        "sourcehut",
        "user",
        "repo.git",
        "https://git.sr.ht/~user/repo.git/commit/abc123",
        "https://git.sr.ht/~user/repo.git/tree/abc123/item/docs/%5Bx%5D%20y.md#L3-9",
    ),
    // A DID owner contains colons, which must not be read as the scheme of a URL.
    (
        "tangled",
        "did:plc:abc123",
        "core",
        "https://tangled.org/did:plc:abc123/core/commit/abc123",
        "https://tangled.org/did:plc:abc123/core/blob/abc123/docs/%5Bx%5D%20y.md#L3-9",
    ),
    (
        "tangled self-hosted",
        "did:plc:abc123",
        "core",
        "https://tangled.example.com/did:plc:abc123/core/commit/abc123",
        "https://tangled.example.com/did:plc:abc123/core/blob/abc123/docs/%5Bx%5D%20y.md#L3-9",
    ),
];

#[test]
fn every_provider_links_to_commits_and_escaped_file_selections() {
    for &(kind, owner, repo, commit_page, file_page) in WEB_PAGES {
        let provider = provider(kind);
        let commit = provider.build_commit_permalink(
            &parsed_remote(owner, repo),
            BuildCommitPermalinkParams { sha: "abc123" },
        );
        assert_eq!(commit.as_str(), commit_page, "{kind}");

        let file = provider.build_permalink(
            parsed_remote(owner, repo),
            BuildPermalinkParams::new("abc123", &repo_path("docs/[x] y.md"), Some(2..8)),
        );
        assert_eq!(file.as_str(), file_page, "{kind}");
    }
}

/// Provider, remote URL, owner, repository.
const REMOTES: &[(&str, &str, &str, &str)] = &[
    (
        "azure",
        "https://dev.azure.com/org/project/_git/repo.git",
        "org/project",
        "repo",
    ),
    (
        "azure",
        "git@ssh.dev.azure.com:v3/org/project/repo.git",
        "org/project",
        "repo",
    ),
    (
        "azure",
        "https://org.visualstudio.com/project/_git/repo.git",
        "org/project",
        "repo",
    ),
    (
        "azure",
        "https://org.visualstudio.com/DefaultCollection/project/_git/repo.git",
        "org/project",
        "repo",
    ),
    (
        "bitbucket",
        "https://bitbucket.org/team/sub/repo.git",
        "team/sub",
        "repo",
    ),
    (
        "bitbucket",
        "https://bitbucket.org/owner/repo.git.git",
        "owner",
        "repo",
    ),
    (
        "bitbucket self-hosted",
        "https://bitbucket.company.com/scm/scm/repo.git",
        "scm",
        "repo",
    ),
    (
        "chromium",
        "https://chromium.googlesource.com/a/b/c",
        "",
        "a/b/c",
    ),
    (
        "chromium",
        "ssh://git@chromium.googlesource.com/chromium/src.git",
        "",
        "chromium/src",
    ),
    (
        "chromium",
        "https://user@chromium.googlesource.com/src.git.git",
        "",
        "src",
    ),
    (
        "chromium",
        "https://chromium.googlesource.com/chromium/src/",
        "",
        "chromium/src",
    ),
    (
        "chromium",
        "https://chromium.googlesource.com/chromium/src.git/",
        "",
        "chromium/src",
    ),
    (
        "forgejo",
        "https://codeberg.org/owner/repo/src/branch/main",
        "owner",
        "repo",
    ),
    (
        "gitea",
        "https://gitea.com/owner/repo/issues/1",
        "owner",
        "repo",
    ),
    (
        "gitee",
        "https://gitee.com/owner/repo/tree/master",
        "owner",
        "repo",
    ),
    (
        "github",
        "https://github.com//owner/repo.git",
        "owner",
        "repo",
    ),
    ("github", "https://github.com/owner/repo/", "owner", "repo"),
    (
        "github",
        "https://github.com/owner/repo/tree/main",
        "owner",
        "repo",
    ),
    (
        "github",
        "https://github.com/Owner/Repo.git.git",
        "Owner",
        "Repo",
    ),
    ("github", "someone@github.com:owner/repo", "owner", "repo"),
    (
        "gitlab",
        "https://gitlab.com/a/b/c/repo.git.git",
        "a/b/c",
        "repo",
    ),
    (
        "gitlab",
        "git@gitlab.com:group/sub/repo.git",
        "group/sub",
        "repo",
    ),
    (
        "sourcehut",
        "https://git.sr.ht/~~user/repo/tree/main",
        "user",
        "repo",
    ),
    ("sourcehut", "git@git.sr.ht:user/repo", "user", "repo"),
    (
        "tangled",
        "https://tangled.org/@did:plc:abc/core",
        "did:plc:abc",
        "core",
    ),
    (
        "tangled",
        "https://tangled.org/user.tngl.sh/zed.git/tree/main",
        "user.tngl.sh",
        "zed",
    ),
];

#[test]
fn owner_and_repository_are_read_from_unusual_remote_urls() {
    for &(kind, url, owner, repo) in REMOTES {
        assert_eq!(
            provider(kind).parse_remote_url(url),
            Some(parsed_remote(owner, repo)),
            "{kind}: {url}"
        );
    }
}

/// Provider, a remote URL that it must leave to others.
const FOREIGN_REMOTES: &[(&str, &str)] = &[
    ("azure", "https://azure.example.com/org/project/_git/repo"),
    ("azure", "https://dev.azure.com/org"),
    ("azure", "https://dev.azure.com/org/project/_git"),
    ("azure", "git@ssh.dev.azure.com:v3/org/project"),
    ("azure", "https://org.visualstudio.com/DefaultCollection"),
    ("bitbucket", "https://bitbucket.company.com/owner/repo.git"),
    (
        "chromium",
        "https://chromium-review.googlesource.com/chromium/src",
    ),
    ("forgejo", "https://forgejo.example.com/owner/repo.git"),
    ("forgejo", "https://codeberg.org/owner"),
    ("gitea", "https://gitea.company.com/owner/repo.git"),
    ("gitea", "https://gitea.com/owner"),
    ("gitee", "https://gitee.example.com/owner/repo.git"),
    ("gitee", "https://gitee.com/owner"),
    ("github", "https://gitlab.com/owner/repo.git"),
    ("github", "https://github.enterprise.com/owner/repo.git"),
    ("github", "https://github.com/owner"),
    ("github", "not a url"),
    ("github", "file:///tmp/repo"),
    ("gitlab", "https://gitlab.company.com/owner/repo.git"),
    ("sourcehut", "https://sourcehut.example.com/~user/repo"),
    ("sourcehut", "https://git.sr.ht/~user"),
    ("tangled", "https://tangled.example.com/user/repo"),
    ("tangled", "https://tangled.org/user.tngl.sh"),
];

#[test]
fn remotes_of_other_hosts_and_without_a_repository_are_ignored() {
    for &(kind, url) in FOREIGN_REMOTES {
        assert_eq!(provider(kind).parse_remote_url(url), None, "{kind}: {url}");
    }
}

#[test]
fn a_self_hosted_provider_is_not_made_for_the_public_or_an_unrelated_host() {
    fn is_refused(kind: &str, url: &str) -> bool {
        match kind {
            "bitbucket" => Bitbucket::from_remote_url(url).is_err(),
            "forgejo" => Forgejo::from_remote_url(url).is_err(),
            "gitea" => Gitea::from_remote_url(url).is_err(),
            "github" => Github::from_remote_url(url).is_err(),
            "gitlab" => Gitlab::from_remote_url(url).is_err(),
            "sourcehut" => SourceHut::from_remote_url(url).is_err(),
            _ => panic!("no self-hosted provider called {kind}"),
        }
    }

    for (kind, public_host) in [
        ("bitbucket", "bitbucket.org"),
        ("forgejo", "codeberg.org"),
        ("gitea", "gitea.com"),
        ("github", "github.com"),
        ("gitlab", "gitlab.com"),
        ("sourcehut", "git.sr.ht"),
    ] {
        for url in [
            format!("git@{public_host}:owner/repo.git"),
            format!("https://{public_host}/owner/repo"),
            "https://git.example.com/owner/repo.git".to_string(),
        ] {
            assert!(is_refused(kind, &url), "{kind}: {url}");
        }
    }
}

/// Provider, owner, repository, commit message, the pull request it names.
const PULL_REQUESTS: &[(&str, &str, &str, &str, Option<(u32, &str)>)] = &[
    (
        "azure",
        "org/project",
        "repo",
        "Details\n\nMerged PR 12: later",
        None,
    ),
    (
        "azure",
        "org/project",
        "repo",
        " Merged PR 12: indented",
        None,
    ),
    (
        "azure",
        "org/project",
        "repo",
        "Merged PR 12 extra: no",
        None,
    ),
    (
        "bitbucket",
        "owner",
        "repo",
        "Merge feature (pull request #55) into main",
        Some((55, "https://bitbucket.org/owner/repo/pull-requests/55")),
    ),
    (
        "bitbucket",
        "owner",
        "repo",
        "Merge branch\n\n(pull request #9)",
        None,
    ),
    (
        "chromium",
        "",
        "chromium/src",
        "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/123/files",
        Some((
            123,
            "https://chromium-review.googlesource.com/c/chromium/src/+/123",
        )),
    ),
    (
        "chromium",
        "",
        "chromium/dev",
        "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/42",
        None,
    ),
    (
        "chromium",
        "",
        "chromium/src",
        "Reviewed-on: https://chromium-review.googlesource.com/c/chromium/src/sub/+/42",
        None,
    ),
    (
        "github self-hosted",
        "team",
        "project",
        "Merge (#7)\n\nDetails",
        Some((7, "https://github.example.com/team/project/pull/7")),
    ),
    ("github", "owner", "repo", "Fix bug (#56) more", None),
    ("github", "owner", "repo", "Subject\n\nBody (#78)", None),
    (
        "github",
        "owner",
        "repo",
        "Fix bug (#99999999999999999999)",
        None,
    ),
    (
        "gitlab",
        "group/sub",
        "project",
        "Merge branch 'x'\n\nSee merge request group/sub/project!99",
        Some((
            99,
            "https://gitlab.com/group/sub/project/-/merge_requests/99",
        )),
    ),
    ("gitlab", "owner", "repo", "Fix bug (!123) extra", None),
    ("gitlab", "owner", "repo", "See merge request !42", None),
];

#[test]
fn a_commit_message_links_to_the_pull_request_it_names() {
    for &(kind, owner, repo, message, expected) in PULL_REQUESTS {
        let pull_request = provider(kind)
            .extract_pull_request(&parsed_remote(owner, repo), message)
            .map(|pull_request| (pull_request.number, pull_request.url.to_string()));
        assert_eq!(
            pull_request,
            expected.map(|(number, url)| (number, url.to_string())),
            "{kind}: {message:?}"
        );
    }
}

/// Answers every request with the first response whose key is part of the requested URL, and
/// returns the avatar URL together with the requested URLs.
fn look_up_avatar(
    provider: &(dyn GitHostingProvider + Send + Sync),
    responses: &'static [(&'static str, &'static str)],
) -> (Option<String>, Vec<String>) {
    let requested_urls = Arc::new(Mutex::new(Vec::new()));
    let client = http_client::FakeHttpClient::create({
        let requested_urls = requested_urls.clone();
        move |request| {
            let url = request.uri().to_string();
            let body = responses
                .iter()
                .find(|(key, _)| url.contains(key))
                .map_or("{}", |(_, body)| body);
            requested_urls.lock().unwrap().push(url);
            async move { Ok(http_client::Response::builder().body(body.into())?) }
        }
    });

    let avatar_url = futures::executor::block_on(provider.commit_author_avatar_url(
        "owner",
        "repo",
        "abc123".into(),
        None,
        client,
    ))
    .unwrap()
    .map(|url| url.to_string());
    let requested_urls = requested_urls.lock().unwrap().clone();
    (avatar_url, requested_urls)
}

/// Provider, response of its server, the URL it asks, the avatar URL.
const AVATARS: &[(&str, &[(&str, &str)], &str, Option<&str>)] = &[
    (
        "bitbucket",
        &[(
            "",
            r#"{"author":{"user":{"links":{"avatar":{"href":"https://bitbucket.org/a.png"}}}}}"#,
        )],
        "https://api.bitbucket.org/2.0/repositories/owner/repo/commit/abc123",
        Some("https://bitbucket.org/a.png"),
    ),
    (
        "bitbucket self-hosted",
        &[(
            "",
            r#"{"author":{"avatarUrl":"https://bitbucket.company.com/a.png"}}"#,
        )],
        "https://bitbucket.company.com/rest/api/latest/projects/owner/repos/repo/commits/abc123?avatarSize=128",
        Some("https://bitbucket.company.com/a.png"),
    ),
    // Gerrit starts its JSON with a line that keeps browsers from running it.
    (
        "chromium",
        &[(
            "",
            ")]}'\n{\"owner\":{\"_account_id\":9},\"status\":\"NEW\"}",
        )],
        "https://chromium-review.googlesource.com/changes/abc123",
        Some("https://chromium-review.googlesource.com/accounts/9/avatar?size=128"),
    ),
    (
        "forgejo",
        &[(
            "",
            r#"{"commit":{"author":{"name":"A","email":"a@example.com","date":"2024-01-01"}},"author":{"login":"a","id":7,"avatar_url":"https://codeberg.org/a.png"}}"#,
        )],
        "https://codeberg.org/api/v1/repos/owner/repo/git/commits/abc123?stat=false&verification=false&files=false",
        Some("https://codeberg.org/a.png?size=128"),
    ),
    (
        "gitea",
        &[(
            "",
            r#"{"author":{"avatar_url":"https://secure.gravatar.com/a?d=x"}}"#,
        )],
        "https://gitea.com/api/v1/repos/owner/repo/git/commits/abc123?stat=false&verification=false&files=false",
        Some("https://secure.gravatar.com/a?s=128"),
    ),
    (
        "gitea",
        &[("", "{}")],
        "https://gitea.com/api/v1/repos/owner/repo/git/commits/abc123?stat=false&verification=false&files=false",
        None,
    ),
    (
        "gitee",
        &[("", r#"{"author":{"avatar_url":"https://gitee.com/a.png"}}"#)],
        "https://gitee.com/api/v5/repos/owner/repo/commits/abc123",
        Some("https://gitee.com/a.png?width=128"),
    ),
    // Without an email address GitHub is asked for the commit.
    (
        "github",
        &[(
            "",
            r#"{"commit":{"author":{"email":"a@example.com"}},"author":{"id":1,"avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"}}"#,
        )],
        "https://api.github.com/repos/owner/repo/commits/abc123",
        Some("https://avatars.githubusercontent.com/u/1?size=128"),
    ),
];

#[test]
fn avatar_of_a_commit_author_is_taken_from_the_server_response() {
    for &(kind, responses, request, expected) in AVATARS {
        let (avatar_url, requested_urls) = look_up_avatar(provider(kind).as_ref(), responses);
        assert_eq!(requested_urls, [request], "{kind}");
        assert_eq!(avatar_url.as_deref(), expected, "{kind}");
    }
}

#[test]
fn gitlab_asks_for_the_avatar_of_the_commit_author_by_escaped_email() {
    let (avatar_url, requested_urls) = look_up_avatar(
        &Gitlab::public_instance(),
        &[
            (
                "/avatar?",
                r#"{"avatar_url":"https://gitlab.com/avatar.png?x=1"}"#,
            ),
            ("", r#"{"author_email":"first+last@example.com"}"#),
        ],
    );

    assert_eq!(
        requested_urls,
        [
            "https://gitlab.com/api/v4/projects/owner%2Frepo/repository/commits/abc123",
            "https://gitlab.com/api/v4/avatar?email=first%2Blast%40example.com",
        ]
    );
    assert_eq!(
        avatar_url.as_deref(),
        Some("https://gitlab.com/avatar.png?width=128")
    );
}

fn commit_permalink(provider: &dyn GitHostingProvider, remote_url: &str) -> Option<String> {
    let remote = provider.parse_remote_url(remote_url)?;
    Some(
        provider
            .build_commit_permalink(&remote, BuildCommitPermalinkParams { sha: "abc123" })
            .to_string(),
    )
}

#[test]
fn self_hosted_instance_is_detected_from_an_scp_remote_of_any_user() {
    let remote_url = "gitlab@gitlab.corp.example:group/repo.git";

    let permalink = Gitlab::from_remote_url(remote_url)
        .ok()
        .and_then(|provider| commit_permalink(&provider, remote_url));

    assert_eq!(
        permalink.as_deref(),
        Some("https://gitlab.corp.example/group/repo/-/commit/abc123")
    );
}

#[test]
fn self_hosted_permalinks_keep_the_port_of_the_web_remote() {
    let remote_url = "https://gitlab.corp.example:8443/group/repo.git";
    let provider = Gitlab::from_remote_url(remote_url).unwrap();
    assert_eq!(
        commit_permalink(&provider, remote_url).as_deref(),
        Some("https://gitlab.corp.example:8443/group/repo/-/commit/abc123")
    );

    let ssh_remote_url = "ssh://git@gitlab.corp.example:2222/group/repo.git";
    let provider = Gitlab::from_remote_url(ssh_remote_url).unwrap();
    assert_eq!(
        commit_permalink(&provider, ssh_remote_url).as_deref(),
        Some("https://gitlab.corp.example/group/repo/-/commit/abc123")
    );
}

#[test]
fn host_of_an_ssh_remote_is_compared_ignoring_case() {
    assert_eq!(
        commit_permalink(&Github::public_instance(), "git@GitHub.com:owner/repo.git").as_deref(),
        Some("https://github.com/owner/repo/commit/abc123")
    );
}

#[test]
fn ssh_over_https_port_hosts_belong_to_the_public_instance() {
    assert_eq!(
        commit_permalink(
            &Github::public_instance(),
            "ssh://git@ssh.github.com:443/owner/repo.git"
        )
        .as_deref(),
        Some("https://github.com/owner/repo/commit/abc123")
    );
    assert_eq!(
        commit_permalink(
            &Gitlab::public_instance(),
            "ssh://git@altssh.gitlab.com:443/owner/repo.git"
        )
        .as_deref(),
        Some("https://gitlab.com/owner/repo/-/commit/abc123")
    );
    assert_eq!(
        commit_permalink(
            &Bitbucket::public_instance(),
            "ssh://git@altssh.bitbucket.org:443/owner/repo.git"
        )
        .as_deref(),
        Some("https://bitbucket.org/owner/repo/commits/abc123")
    );
}

#[test]
fn trailing_slash_of_a_remote_url_is_not_part_of_the_repository_name() {
    assert_eq!(
        commit_permalink(&Gitlab::public_instance(), "https://gitlab.com/group/repo/").as_deref(),
        Some("https://gitlab.com/group/repo/-/commit/abc123")
    );
    assert_eq!(
        commit_permalink(
            &Bitbucket::public_instance(),
            "https://bitbucket.org/owner/repo.git/"
        )
        .as_deref(),
        Some("https://bitbucket.org/owner/repo/commits/abc123")
    );
    assert_eq!(
        commit_permalink(&Chromium, "https://chromium.googlesource.com/chromium/src/").as_deref(),
        Some("https://chromium.googlesource.com/chromium/src/+/abc123")
    );
    assert_eq!(
        commit_permalink(
            &Chromium,
            "https://chromium.googlesource.com/chromium/src.git/"
        )
        .as_deref(),
        Some("https://chromium.googlesource.com/chromium/src/+/abc123")
    );
}

#[test]
fn chromium_commit_message_links_its_review_for_a_remote_with_a_trailing_slash() {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    registry.register_hosting_provider(Arc::new(Chromium));

    for remote_url in [
        "https://chromium.googlesource.com/chromium/src/",
        "https://chromium.googlesource.com/chromium/src.git/",
    ] {
        let parsed = ParsedCommitMessage::parse(
            "abc123".to_string(),
            "Fix a bug\n\nReviewed-on: https://chromium-review.googlesource.com/c/chromium/src/+/3310961\n"
                .to_string(),
            Some(remote_url),
            Some(registry.clone()),
        );

        assert_eq!(
            parsed
                .pull_request
                .map(|pull_request| (pull_request.number, pull_request.url.to_string())),
            Some((
                3310961,
                "https://chromium-review.googlesource.com/c/chromium/src/+/3310961".to_string(),
            )),
            "{remote_url}"
        );
    }
}

#[test]
fn scp_path_starting_with_a_slash_keeps_owner_and_repository() {
    assert_eq!(
        commit_permalink(&Gitea::public_instance(), "git@gitea.com:/owner/repo.git").as_deref(),
        Some("https://gitea.com/owner/repo/commit/abc123")
    );
    assert_eq!(
        commit_permalink(&Gitee, "git@gitee.com:/owner/repo.git").as_deref(),
        Some("https://gitee.com/owner/repo/commit/abc123")
    );
}

#[test]
fn legacy_azure_ssh_remote_points_at_the_organization_project() {
    assert_eq!(
        commit_permalink(&Azure, "org@vs-ssh.visualstudio.com:v3/org/project/repo").as_deref(),
        Some("https://dev.azure.com/org/project/_git/repo/commit/abc123")
    );
}

#[test]
fn a_commit_message_is_linked_to_the_first_registered_provider_of_its_remote() {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    registry.register_hosting_provider(Arc::new(Gitlab::public_instance()));
    registry.register_hosting_provider(Arc::new(Github::public_instance()));
    let parse = |remote_url| {
        ParsedCommitMessage::parse(
            "abc123".to_string(),
            "Fix (#7)".to_string(),
            remote_url,
            Some(registry.clone()),
        )
    };

    let linked = parse(Some("git@github.com:owner/repo.git"));
    assert_eq!(
        linked.permalink.map(String::from).as_deref(),
        Some("https://github.com/owner/repo/commit/abc123")
    );
    assert_eq!(linked.pull_request.map(|request| request.number), Some(7));
    assert_eq!(
        linked
            .remote
            .map(|remote| (remote.host.name(), remote.owner, remote.repo)),
        Some(("GitHub".to_string(), "owner".into(), "repo".into()))
    );

    for remote_url in [None, Some("https://unknown.example/owner/repo")] {
        let unlinked = parse(remote_url);
        assert_eq!(unlinked.message.as_ref(), "Fix (#7)");
        assert!(unlinked.permalink.is_none(), "{remote_url:?}");
        assert!(unlinked.remote.is_none(), "{remote_url:?}");
    }
}

#[test]
fn providers_from_settings_are_replaced_and_the_built_in_ones_stay() {
    let registry = GitHostingProviderRegistry::new();
    registry.register_hosting_provider(Arc::new(Github::public_instance()));
    for name in ["First", "Second"] {
        let url = Url::parse("https://git.example.com").unwrap();
        registry
            .set_setting_providers([Arc::new(Gitea::new(name, url).unwrap())
                as Arc<dyn GitHostingProvider + Send + Sync>]);
        let names = registry
            .list_hosting_providers()
            .iter()
            .map(|provider| provider.name())
            .collect::<Vec<_>>();
        assert_eq!(names, ["GitHub", name]);
    }
}

/// Remote URL, its host.
const HOSTS: &[(&str, Option<&str>)] = &[
    (
        "https://user:password@git.example.com:8443/owner/repo.git",
        Some("git.example.com"),
    ),
    ("ssh://git@github.com/owner/repo.git", Some("github.com")),
    (
        "git://git.example.com/owner/repo.git",
        Some("git.example.com"),
    ),
    ("https://GitHub.COM/owner/repo.git", Some("github.com")),
    ("git@host:repo", Some("host")),
    ("", None),
    ("owner/repo", None),
    ("file:///tmp/repo", None),
    ("ssh://", None),
    ("git@", None),
];

#[test]
fn the_host_of_a_remote_url_is_found_or_reported_missing() {
    for &(url, host) in HOSTS {
        assert_eq!(
            get_host_from_git_remote_url(url).ok().as_deref(),
            host,
            "{url:?}"
        );
    }
}

#[test]
fn a_remote_path_that_looks_like_an_address_still_gives_a_permalink() {
    // `http:/[/...` read as an address of its own has a broken host and can't be parsed.
    let github = provider("github");
    let remote = github
        .parse_remote_url("git@github.com:http:/[.git")
        .unwrap();
    let permalink =
        github.build_commit_permalink(&remote, BuildCommitPermalinkParams { sha: "abc" });
    assert_eq!(permalink.as_str(), "https://github.com/http:/[/commit/abc");
    let path = repo_path("main.rs");
    let permalink = github.build_permalink(remote, BuildPermalinkParams::new("abc", &path, None));
    assert_eq!(
        permalink.as_str(),
        "https://github.com/http:/[/blob/abc/main.rs"
    );
}
