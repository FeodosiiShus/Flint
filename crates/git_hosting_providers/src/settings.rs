use std::sync::Arc;

use git::GitHostingProviderRegistry;
use gpui::App;
use settings::{
    GitHostingProviderConfig, GitHostingProviderKind, RegisterSetting, Settings, SettingsStore,
};
use url::Url;
use util::ResultExt as _;

use crate::{Bitbucket, Forgejo, Gitea, Github, Gitlab, SourceHut, Tangled};

pub(crate) fn init(cx: &mut App) {
    init_git_hosting_provider_settings(cx);
}

fn init_git_hosting_provider_settings(cx: &mut App) {
    update_git_hosting_providers_from_settings(cx);

    cx.observe_global::<SettingsStore>(update_git_hosting_providers_from_settings)
        .detach();
}

fn provider_from_config(
    provider: &GitHostingProviderConfig,
) -> Option<Arc<dyn git::GitHostingProvider + Send + Sync>> {
    let url = Url::parse(&provider.base_url).log_err()?;

    let built: Option<Arc<dyn git::GitHostingProvider + Send + Sync>> = match provider.provider {
        GitHostingProviderKind::Bitbucket => {
            Bitbucket::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
        GitHostingProviderKind::Github => {
            Github::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
        GitHostingProviderKind::Gitlab => {
            Gitlab::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
        GitHostingProviderKind::Gitea => Gitea::new(&provider.name, url).map(|p| Arc::new(p) as _),
        GitHostingProviderKind::Forgejo => {
            Forgejo::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
        GitHostingProviderKind::SourceHut => {
            SourceHut::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
        GitHostingProviderKind::Tangled => {
            Tangled::new(&provider.name, url).map(|p| Arc::new(p) as _)
        }
    };
    if built.is_none() {
        // Permalinks are built with `Url::join`, which always fails on such a base.
        log::error!(
            "skipping git hosting provider {}: {:?} cannot be a base URL",
            provider.name,
            provider.base_url
        );
    }
    built
}

fn update_git_hosting_providers_from_settings(cx: &mut App) {
    let settings_store = cx.global::<SettingsStore>();
    let settings = GitHostingProviderSettings::get_global(cx);
    let provider_registry = GitHostingProviderRegistry::global(cx);

    let local_values: Vec<GitHostingProviderConfig> = settings_store
        .get_all_locals::<GitHostingProviderSettings>()
        .into_iter()
        .flat_map(|(_, _, providers)| providers.git_hosting_providers.clone())
        .collect();

    let iter = settings
        .git_hosting_providers
        .clone()
        .into_iter()
        .chain(local_values)
        .filter_map(|provider| provider_from_config(&provider));

    provider_registry.set_setting_providers(iter);
}

#[derive(Debug, Clone, RegisterSetting)]
pub struct GitHostingProviderSettings {
    pub git_hosting_providers: Vec<GitHostingProviderConfig>,
}

impl Settings for GitHostingProviderSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        Self {
            git_hosting_providers: content
                .project
                .git_hosting_providers
                .clone()
                .expect("set in default.json")
                .into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_with_cannot_be_a_base_url_is_skipped() {
        // User settings are outside data: a base_url like `did:plc:…` parses
        // as a URL but cannot be a base for `Url::join`, so building a
        // permalink from it would fail. Such a provider is skipped instead.
        let provider = GitHostingProviderConfig {
            provider: GitHostingProviderKind::Github,
            base_url: "did:plc:z72i7hdynmk6r22z27h6tvur".into(),
            name: "Bad Provider и 🎉".into(),
        };
        assert!(provider_from_config(&provider).is_none());

        let provider = GitHostingProviderConfig {
            provider: GitHostingProviderKind::Github,
            base_url: "https://github.example.com".into(),
            name: "Good Provider".into(),
        };
        assert!(provider_from_config(&provider).is_some());
    }
}
