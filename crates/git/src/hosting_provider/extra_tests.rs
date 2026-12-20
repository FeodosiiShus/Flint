use std::str::FromStr;
use std::sync::Arc;

use url::Url;

use crate::RemoteUrl;
use crate::repository::RepoPath;

use super::*;

struct TestProvider {
    name: &'static str,
    host: &'static str,
    supports_avatars: bool,
}

impl TestProvider {
    fn new(name: &'static str, host: &'static str) -> Self {
        Self {
            name,
            host,
            supports_avatars: true,
        }
    }
}

impl GitHostingProvider for TestProvider {
    fn name(&self) -> String {
        self.name.to_string()
    }

    fn base_url(&self) -> Url {
        Url::parse(&format!("https://{}", self.host)).unwrap()
    }

    fn build_commit_permalink(
        &self,
        remote: &ParsedGitRemote,
        params: BuildCommitPermalinkParams,
    ) -> Url {
        self.base_url()
            .join(&format!(
                "{}/{}/commit/{}",
                remote.owner, remote.repo, params.sha
            ))
            .unwrap()
    }

    fn build_permalink(&self, remote: ParsedGitRemote, params: BuildPermalinkParams) -> Url {
        self.base_url()
            .join(&format!(
                "{}/{}/blob/{}/{}",
                remote.owner, remote.repo, params.sha, params.path
            ))
            .unwrap()
    }

    fn supports_avatars(&self) -> bool {
        self.supports_avatars
    }

    fn format_line_number(&self, line: u32) -> String {
        format!("L{line}")
    }

    fn format_line_numbers(&self, start_line: u32, end_line: u32) -> String {
        format!("L{start_line}-L{end_line}")
    }

    fn parse_remote_url(&self, url: &str) -> Option<ParsedGitRemote> {
        let url = Url::parse(url).ok()?;
        if url.host_str() != Some(self.host) {
            return None;
        }
        let mut segments = url.path_segments()?;
        let owner = segments.next()?;
        let repo = segments.next()?.trim_end_matches(".git");
        Some(ParsedGitRemote {
            owner: owner.into(),
            repo: repo.into(),
        })
    }
}

fn path(value: &str) -> RepoPath {
    RepoPath::new(value).unwrap()
}

#[test]
fn build_permalink_params_encodes_each_component() {
    let params = BuildPermalinkParams::new("abc123", &path("dir/file with space.rs"), None);
    assert_eq!(params.sha, "abc123");
    assert_eq!(params.path, "dir/file%20with%20space.rs");
    assert_eq!(params.selection, None);
}

#[test]
fn build_permalink_params_keeps_plain_path() {
    let params = BuildPermalinkParams::new("sha", &path("src/lib.rs"), None);
    assert_eq!(params.path, "src/lib.rs");
}

#[test]
fn build_permalink_params_encodes_brackets_and_hash() {
    let params = BuildPermalinkParams::new("sha", &path("app/blog/[slug]/page.tsx"), None);
    assert_eq!(params.path, "app/blog/%5Bslug%5D/page.tsx");
    let params = BuildPermalinkParams::new("sha", &path("a#b?c%d.rs"), None);
    assert_eq!(params.path, "a%23b%3Fc%25d.rs");
}

#[test]
fn build_permalink_params_encodes_unicode_components() {
    let params = BuildPermalinkParams::new("sha", &path("dir/über.rs"), None);
    assert_eq!(params.path, "dir/%C3%BCber.rs");
}

#[test]
fn build_permalink_params_preserves_selection() {
    let params = BuildPermalinkParams::new("sha", &path("src/lib.rs"), Some(4..9));
    assert_eq!(params.selection, Some(4..9));
}

#[test]
fn build_permalink_params_single_component_path() {
    let params = BuildPermalinkParams::new("sha", &path("README.md"), None);
    assert_eq!(params.path, "README.md");
}

#[test]
fn build_permalink_params_empty_path_is_empty_string() {
    let params = BuildPermalinkParams::new("sha", &path(""), None);
    assert_eq!(params.path, "");
}

#[test]
fn build_permalink_params_multiple_nested_components() {
    let params = BuildPermalinkParams::new("sha", &path("a/b/c/d.rs"), None);
    assert_eq!(params.path, "a/b/c/d.rs");
}

#[test]
fn line_fragment_single_line_selection() {
    let provider = TestProvider::new("A", "a.example");
    assert_eq!(provider.line_fragment(&(0..0)), "L1");
    assert_eq!(provider.line_fragment(&(6..6)), "L7");
    assert_eq!(provider.line_fragment(&(99..99)), "L100");
}

#[test]
fn line_fragment_multi_line_selection() {
    let provider = TestProvider::new("A", "a.example");
    assert_eq!(provider.line_fragment(&(0..1)), "L1-L2");
    assert_eq!(provider.line_fragment(&(23..47)), "L24-L48");
}

#[test]
fn parsed_git_remote_equality_and_debug() {
    let remote = ParsedGitRemote {
        owner: "owner".into(),
        repo: "repo".into(),
    };
    assert_eq!(
        remote,
        ParsedGitRemote {
            owner: "owner".into(),
            repo: "repo".into(),
        }
    );
    assert_ne!(
        remote,
        ParsedGitRemote {
            owner: "other".into(),
            repo: "repo".into(),
        }
    );
    let debug = format!("{remote:?}");
    assert!(debug.contains("owner"));
    assert!(debug.contains("repo"));
}

#[test]
fn git_remote_debug_reports_host_name_owner_and_repo() {
    let remote = GitRemote {
        host: Arc::new(TestProvider::new("TestHost", "test.example")),
        owner: "owner".into(),
        repo: "repo".into(),
    };
    let debug = format!("{remote:?}");
    assert!(debug.contains("TestHost"));
    assert!(debug.contains("owner"));
    assert!(debug.contains("repo"));
}

#[test]
fn git_remote_host_supports_avatars_delegates() {
    let remote = GitRemote {
        host: Arc::new(TestProvider {
            name: "NoAvatars",
            host: "no.example",
            supports_avatars: false,
        }),
        owner: "o".into(),
        repo: "r".into(),
    };
    assert!(!remote.host_supports_avatars());
}

#[test]
fn git_remote_host_supports_avatars_true() {
    let remote = GitRemote {
        host: Arc::new(TestProvider::new("WithAvatars", "yes.example")),
        owner: "o".into(),
        repo: "r".into(),
    };
    assert!(remote.host_supports_avatars());
}

#[test]
fn pull_request_equality_and_clone() {
    let pr = PullRequest {
        number: 42,
        url: Url::parse("https://example.com/pull/42").unwrap(),
    };
    assert_eq!(pr.clone(), pr);
    assert_ne!(
        pr,
        PullRequest {
            number: 43,
            url: Url::parse("https://example.com/pull/42").unwrap(),
        }
    );
}

#[test]
fn registry_starts_empty() {
    let registry = GitHostingProviderRegistry::new();
    assert!(registry.list_hosting_providers().is_empty());
}

#[test]
fn registry_registers_hosting_providers() {
    let registry = GitHostingProviderRegistry::new();
    registry.register_hosting_provider(Arc::new(TestProvider::new("One", "one.example")));
    registry.register_hosting_provider(Arc::new(TestProvider::new("Two", "two.example")));
    let names: Vec<_> = registry
        .list_hosting_providers()
        .iter()
        .map(|provider| provider.name())
        .collect();
    assert_eq!(names, ["One", "Two"]);
}

#[test]
fn registry_setting_providers_replace_previous_setting_providers() {
    let registry = GitHostingProviderRegistry::new();
    registry.register_hosting_provider(Arc::new(TestProvider::new("Default", "default.example")));
    registry.set_setting_providers([Arc::new(TestProvider::new("SettingOne", "s1.example"))
        as Arc<dyn GitHostingProvider + Send + Sync>]);
    let names: Vec<_> = registry
        .list_hosting_providers()
        .iter()
        .map(|provider| provider.name())
        .collect();
    assert_eq!(names, ["Default", "SettingOne"]);
    registry.set_setting_providers([Arc::new(TestProvider::new("SettingTwo", "s2.example"))
        as Arc<dyn GitHostingProvider + Send + Sync>]);
    let names: Vec<_> = registry
        .list_hosting_providers()
        .iter()
        .map(|provider| provider.name())
        .collect();
    assert_eq!(names, ["Default", "SettingTwo"]);
}

#[test]
fn registry_parse_remote_url_finds_first_matching_provider() {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    registry.register_hosting_provider(Arc::new(TestProvider::new("One", "one.example")));
    registry.register_hosting_provider(Arc::new(TestProvider::new("Two", "two.example")));
    let (provider, remote) =
        parse_git_remote_url(registry, "https://two.example/owner/repo.git").unwrap();
    assert_eq!(provider.name(), "Two");
    assert_eq!(&*remote.owner, "owner");
    assert_eq!(&*remote.repo, "repo");
}

#[test]
fn registry_parse_remote_url_returns_none_without_match() {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    registry.register_hosting_provider(Arc::new(TestProvider::new("One", "one.example")));
    assert!(parse_git_remote_url(registry, "https://other.example/o/r").is_none());
}

#[test]
fn registry_parse_remote_url_empty_registry_returns_none() {
    let registry = Arc::new(GitHostingProviderRegistry::new());
    assert!(parse_git_remote_url(registry, "https://github.com/o/r").is_none());
}

#[test]
fn provider_default_create_pull_request_url_is_none() {
    let provider = TestProvider::new("A", "a.example");
    let remote = ParsedGitRemote {
        owner: "o".into(),
        repo: "r".into(),
    };
    assert_eq!(
        provider.build_create_pull_request_url(&remote, "feature"),
        None
    );
}

#[test]
fn provider_default_extract_pull_request_is_none() {
    let provider = TestProvider::new("A", "a.example");
    let remote = ParsedGitRemote {
        owner: "o".into(),
        repo: "r".into(),
    };
    assert_eq!(provider.extract_pull_request(&remote, "message (#1)"), None);
}

#[test]
fn build_commit_permalink_params_store_sha() {
    let params = BuildCommitPermalinkParams { sha: "deadbeef" };
    assert_eq!(params.sha, "deadbeef");
}

#[test]
fn remote_url_parse_scp_like_url_supports_deref_methods() {
    let url = RemoteUrl::from_str("git@github.com:owner/repo.git").unwrap();
    assert_eq!(url.scheme(), "ssh");
    assert_eq!(url.host_str(), Some("github.com"));
    assert_eq!(url.path(), "/owner/repo.git");
}

#[test]
fn test_provider_parse_remote_url_handles_scp_input_via_url_parse() {
    let provider = TestProvider::new("A", "a.example");
    assert!(provider.parse_remote_url("not a url").is_none());
    assert!(
        provider
            .parse_remote_url("https://a.example/owner/repo.git")
            .is_some()
    );
}
