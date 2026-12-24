use std::sync::Arc;

use git::{BuildCommitPermalinkParams, GitHostingProvider};

use super::{Azure, Bitbucket, Gitea, Gitee, Github, Gitlab, get_host_from_git_remote_url};

macro_rules! host_valid_cases {
    ($($name:ident: $input:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(get_host_from_git_remote_url($input).unwrap(), $expected);
            }
        )*
    };
}

host_valid_cases! {
    host_scp_github: "git@github.com:zed-industries/zed.git" => "github.com",
    host_scp_azure_ssh: "git@ssh.dev.azure.com:v3/org/project/repo" => "ssh.dev.azure.com",
    host_scp_dotted_host: "git@my.super.long.subdomain.com:org/repo.git" => "my.super.long.subdomain.com",
    host_scp_hyphenated_host: "git@my-host.example.com:org/repo" => "my-host.example.com",
    host_scp_no_path: "git@host:repo" => "host",
    host_https_basic: "https://github.com/owner/repo.git" => "github.com",
    host_https_with_user: "https://user@github.com/owner/repo.git" => "github.com",
    host_https_with_credentials: "https://user:pass@git.example.com/owner/repo.git" => "git.example.com",
    host_http_basic: "http://git.example.com/owner/repo" => "git.example.com",
    host_https_with_port: "https://git.example.com:8443/owner/repo" => "git.example.com",
    host_ssh_scheme: "ssh://git@github.com/owner/repo.git" => "github.com",
    host_git_scheme: "git://git.example.com/owner/repo.git" => "git.example.com",
    host_https_uppercase_domain: "https://GitHub.COM/owner/repo.git" => "github.com",
    host_https_with_query: "https://git.example.com/owner/repo?x=1" => "git.example.com",
    host_https_with_fragment: "https://git.example.com/owner/repo#frag" => "git.example.com",
    host_https_nested_path: "https://git.example.com/group/sub/repo.git" => "git.example.com",
}

macro_rules! host_invalid_cases {
    ($($name:ident: $input:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(get_host_from_git_remote_url($input).is_err());
            }
        )*
    };
}

host_invalid_cases! {
    host_rejects_empty: "",
    host_rejects_relative_path: "owner/repo",
    host_rejects_file_url: "file:///tmp/repo",
    host_rejects_plain_word: "not a url",
    host_rejects_malformed_http: "http://",
    host_rejects_malformed_ssh: "ssh://",
    host_rejects_git_at_without_colon: "git@",
}

#[test]
fn host_error_mentions_missing_host() {
    let error = get_host_from_git_remote_url("file:///tmp/repo").unwrap_err();
    assert!(error.to_string().contains("URL has no host"));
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
fn gitlab_avatar_lookup_escapes_the_author_email() {
    let requested_urls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let client = http_client::FakeHttpClient::create({
        let requested_urls = requested_urls.clone();
        move |request| {
            let url = request.uri().to_string();
            let body = if url.contains("/avatar?") {
                r#"{"avatar_url":"https://gitlab.com/avatar.png"}"#
            } else {
                r#"{"author_email":"first+last@example.com"}"#
            };
            if let Ok(mut requested_urls) = requested_urls.lock() {
                requested_urls.push(url);
            }
            async move { Ok(http_client::Response::builder().body(body.into())?) }
        }
    });

    futures::executor::block_on(Gitlab::public_instance().commit_author_avatar_url(
        "owner",
        "repo",
        "abc123".into(),
        None,
        client,
    ))
    .unwrap();

    let requested_urls = requested_urls.lock().unwrap();
    assert_eq!(
        requested_urls.last().map(String::as_str),
        Some("https://gitlab.com/api/v4/avatar?email=first%2Blast%40example.com")
    );
}
