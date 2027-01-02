#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
mod providers;
mod settings;

use std::str::FromStr;
use std::sync::Arc;

use anyhow::Context as _;
use anyhow::Result;
use git::GitHostingProviderRegistry;
use git::repository::GitRepository;
use git_remote_url::RemoteUrl;
use gpui::App;
use url::Url;

pub use crate::providers::*;
pub use crate::settings::*;

/// Initializes the Git hosting providers.
pub fn init(cx: &mut App) {
    crate::settings::init(cx);

    let provider_registry = GitHostingProviderRegistry::global(cx);
    provider_registry.register_hosting_provider(Arc::new(Azure));
    provider_registry.register_hosting_provider(Arc::new(Bitbucket::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(Chromium));
    provider_registry.register_hosting_provider(Arc::new(Forgejo::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(Gitea::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(Gitee));
    provider_registry.register_hosting_provider(Arc::new(Github::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(Gitlab::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(SourceHut::public_instance()));
    provider_registry.register_hosting_provider(Arc::new(Tangled::public_instance()));
}

/// Registers additional Git hosting providers.
///
/// These require information from the Git repository to construct, so their
/// registration is deferred until we have a Git repository initialized.
pub async fn register_additional_providers(
    provider_registry: Arc<GitHostingProviderRegistry>,
    repository: Arc<dyn GitRepository>,
) {
    let Some(origin_url) = repository.remote_url("origin").await else {
        return;
    };

    if let Ok(gitlab_self_hosted) = Gitlab::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(gitlab_self_hosted));
    } else if let Ok(github_self_hosted) = Github::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(github_self_hosted));
    } else if let Ok(forgejo_self_hosted) = Forgejo::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(forgejo_self_hosted));
    } else if let Ok(gitea_self_hosted) = Gitea::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(gitea_self_hosted));
    } else if let Ok(bitbucket_self_hosted) = Bitbucket::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(bitbucket_self_hosted));
    } else if let Ok(sourcehut_self_hosted) = SourceHut::from_remote_url(&origin_url) {
        provider_registry.register_hosting_provider(Arc::new(sourcehut_self_hosted));
    }
}

pub fn get_host_from_git_remote_url(remote_url: &str) -> Result<String> {
    RemoteUrl::from_str(remote_url)
        .ok()
        .and_then(|remote_url| remote_url.host_str().map(|host| host.to_string()))
        .context("URL has no host")
}

/// The page at `path` below `base_url`, which has to be a URL that can be a base.
///
/// `path` holds names from the remote URL. The `./` keeps a first one such as `http:` from being
/// read as the scheme of another address, which may not even parse.
pub(crate) fn join_path(base_url: &Url, path: &str) -> Url {
    base_url
        .join(&format!("./{path}"))
        .expect("a path that starts with ./ has no scheme or host, and the base can be a base")
}

/// The address of the web pages of the instance that serves `remote_url`. The port of an SSH
/// remote is not the port of the web pages.
pub(crate) fn self_hosted_base_url(remote_url: &str) -> Result<Url> {
    let host = get_host_from_git_remote_url(remote_url)?;
    let mut base_url = Url::parse(&format!("https://{host}"))?;
    let web_port = RemoteUrl::from_str(remote_url)
        .ok()
        .filter(|remote_url| matches!(remote_url.scheme(), "http" | "https"))
        .and_then(|remote_url| remote_url.port());
    if base_url.set_port(web_port).is_err() {
        anyhow::bail!("{remote_url} cannot have a port");
    }
    Ok(base_url)
}

#[cfg(test)]
mod provider_tests;

#[cfg(test)]
mod tests {
    use super::get_host_from_git_remote_url;
    use pretty_assertions::assert_eq;

    #[test]
    fn test_get_host_from_git_remote_url() {
        let tests = [
            (
                "https://jlannister@github.com/some-org/some-repo.git",
                Some("github.com".to_string()),
            ),
            (
                "git@github.com:zed-industries/zed.git",
                Some("github.com".to_string()),
            ),
            (
                "git@my.super.long.subdomain.com:zed-industries/zed.git",
                Some("my.super.long.subdomain.com".to_string()),
            ),
        ];

        for (remote_url, expected_host) in tests {
            let host = get_host_from_git_remote_url(remote_url).ok();
            assert_eq!(host, expected_host);
        }
    }
}
