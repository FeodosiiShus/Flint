#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::str::FromStr;
use std::sync::LazyLock;

use derive_more::Deref;
use regex::Regex;
use url::Url;

/// The URL to a Git remote.
#[derive(Debug, PartialEq, Eq, Clone, Deref)]
pub struct RemoteUrl(Url);

// Detect the `user@` prefix of an SCP-like remote (e.g. `git@host:path`). The
// username may contain anything but the `@`/`:`/`/` that delimit the user,
// host, and path, so match by exclusion rather than an allowlist that misses
// names like `first.last`.
static USERNAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^/@:]+@").expect("Failed to create USERNAME_REGEX"));

// The same form without a user (`host.name:path`). The dot tells a host from a
// URL scheme such as `file:`.
static SCP_HOST_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^/@:]+\.[^/@:]+:").expect("Failed to create SCP_HOST_REGEX"));

impl FromStr for RemoteUrl {
    type Err = url::ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if USERNAME_REGEX.is_match(input)
            || (!input.contains("://") && SCP_HOST_REGEX.is_match(input))
        {
            // Rewrite remote URLs like `git@github.com:user/repo.git` to `ssh://git@github.com/user/repo.git`
            let ssh_url = format!("ssh://{}", input.replacen(':', "/", 1));
            Ok(RemoteUrl(with_web_host(Url::parse(&ssh_url)?)?))
        } else {
            Ok(RemoteUrl(with_web_host(Url::parse(input)?)?))
        }
    }
}

/// The hosts that serve SSH on the HTTPS port, and the hosts of their web pages.
const SSH_HOST_ALIASES: [(&str, &str); 3] = [
    ("ssh.github.com", "github.com"),
    ("altssh.gitlab.com", "gitlab.com"),
    ("altssh.bitbucket.org", "bitbucket.org"),
];

/// Host names are case-insensitive, but [`Url`] lowercases them only for the schemes it knows.
fn with_web_host(mut url: Url) -> Result<Url, url::ParseError> {
    if url.scheme() != "ssh" {
        return Ok(url);
    }
    let Some(host) = url.host_str() else {
        return Ok(url);
    };
    let mut web_host = host.to_ascii_lowercase();
    if let Some((_, alias)) = SSH_HOST_ALIASES
        .iter()
        .find(|(ssh_host, _)| *ssh_host == web_host)
    {
        web_host = alias.to_string();
    }
    if web_host != host {
        url.set_host(Some(&web_host))?;
    }
    Ok(url)
}

impl RemoteUrl {
    /// The parts of the path that name the repository, without the empty ones that a leading or
    /// trailing slash leaves.
    pub fn repository_segments(&self) -> Option<Vec<&str>> {
        Some(
            self.0
                .path_segments()?
                .filter(|segment| !segment.is_empty())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn test_parsing_valid_remote_urls() {
        let valid_urls = vec![
            (
                "https://github.com/octocat/zed.git",
                "https",
                "github.com",
                "/octocat/zed.git",
            ),
            (
                "https://jlannister@github.com/octocat/zed.git",
                "https",
                "github.com",
                "/octocat/zed.git",
            ),
            (
                "git@github.com:octocat/zed.git",
                "ssh",
                "github.com",
                "/octocat/zed.git",
            ),
            (
                "org-000000@github.com:octocat/zed.git",
                "ssh",
                "github.com",
                "/octocat/zed.git",
            ),
            (
                "first.last@gitlab.example.com:group/repo.git",
                "ssh",
                "gitlab.example.com",
                "/group/repo.git",
            ),
            (
                "ssh://git@github.com/octocat/zed.git",
                "ssh",
                "github.com",
                "/octocat/zed.git",
            ),
            (
                "file:///path/to/local/zed",
                "file",
                "",
                "/path/to/local/zed",
            ),
        ];

        for (input, expected_scheme, expected_host, expected_path) in valid_urls {
            let parsed = input.parse::<RemoteUrl>().expect("failed to parse URL");
            let url = parsed.0;
            assert_eq!(
                url.scheme(),
                expected_scheme,
                "unexpected scheme for {input:?}",
            );
            assert_eq!(
                url.host_str().unwrap_or(""),
                expected_host,
                "unexpected host for {input:?}",
            );
            assert_eq!(url.path(), expected_path, "unexpected path for {input:?}");
        }
    }

    #[test]
    fn test_parsing_invalid_remote_urls() {
        let invalid_urls = vec!["not_a_url", "http://"];

        for url in invalid_urls {
            assert!(
                url.parse::<RemoteUrl>().is_err(),
                "expected \"{url}\" to not parse as a Git remote URL",
            );
        }
    }

    #[test]
    fn scp_remotes_without_a_user_or_with_colons_in_the_path_are_read() {
        for (input, host, path) in [
            ("github.com:owner/repo.git", "github.com", "/owner/repo.git"),
            ("git@host:foo:bar/baz", "host", "/foo:bar/baz"),
            (
                "user+tag@git.example.com:team/repo.git",
                "git.example.com",
                "/team/repo.git",
            ),
        ] {
            let parsed = input.parse::<RemoteUrl>().expect("failed to parse URL");
            assert_eq!(parsed.scheme(), "ssh", "{input}");
            assert_eq!(parsed.host_str(), Some(host), "{input}");
            assert_eq!(parsed.path(), path, "{input}");
        }
        for input in ["", "owner/repo.git", "@github.com:owner/repo.git"] {
            assert!(input.parse::<RemoteUrl>().is_err(), "{input:?}");
        }
    }
}
