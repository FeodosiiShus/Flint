#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1977 lines")
)]
use crate::available_languages::{AvailableLanguage, LanguageOrigin};
use crate::{
    CachedLspAdapter, File, Language, LanguageConfig, LanguageId, LanguageMatcher,
    LanguageServerName, LspAdapter, ManifestName, PLAIN_TEXT, ServerActivationRule,
    ServerProjectFit, ToolchainLister, available_languages::AvailableLanguages,
    language_settings::all_language_settings, with_parser,
};
use anyhow::{Context as _, Result, anyhow};
use collections::{FxHashMap, HashMap, HashSet, hash_map};
pub use language_core::{
    BinaryStatus, LanguageName, LanguageQueries, LanguageServerStatusUpdate, QueryFile,
    QueryFileContents, QueryFiles, ServerHealth,
};
use settings::{AllLanguageSettingsContent, LanguageSettingsContent};

use futures::{
    Future,
    channel::{mpsc, oneshot},
    future::{BoxFuture, FutureExt as _},
};
use globset::GlobSet;
use gpui::{App, BackgroundExecutor, EntityId, Subscription};
use lsp::LanguageServerId;
use parking_lot::{Mutex, RwLock};
use postage::watch;

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
};
use text::Rope;
use theme::Theme;

use util::{maybe, post_inc};

pub struct LanguageRegistry {
    state: RwLock<LanguageRegistryState>,
    language_server_download_dir: Option<Arc<Path>>,
    executor: BackgroundExecutor,
    lsp_binary_status_tx: ServerStatusSender,
    #[cfg(any(test, feature = "test-support"))]
    name_or_extension_lookups: std::sync::atomic::AtomicUsize,
}

struct LanguageRegistryState {
    next_language_server_id: usize,
    languages: Vec<Arc<Language>>,
    language_settings: AllLanguageSettingsContent,
    available_languages: AvailableLanguages,
    grammars: HashMap<Arc<str>, AvailableGrammar>,
    lsp_adapters: HashMap<LanguageName, Vec<Arc<CachedLspAdapter>>>,
    all_lsp_adapters: HashMap<LanguageServerName, Arc<CachedLspAdapter>>,
    available_lsp_adapters:
        HashMap<LanguageServerName, Arc<dyn Fn() -> Arc<CachedLspAdapter> + 'static + Send + Sync>>,
    server_activation_rules: HashMap<LanguageServerName, Arc<ServerActivationRule>>,
    server_project_packages: HashMap<LanguageServerName, Arc<[String]>>,
    server_project_fits: HashMap<LanguageServerName, Arc<dyn ServerProjectFit>>,
    loading_languages: HashMap<LanguageId, Vec<oneshot::Sender<Result<Arc<Language>>>>>,
    subscription: (watch::Sender<()>, watch::Receiver<()>),
    theme: Option<Arc<Theme>>,
    version: usize,
    reload_count: usize,

    #[cfg(any(test, feature = "test-support"))]
    fake_server_entries: HashMap<LanguageServerName, FakeLanguageServerEntry>,
}

#[cfg(any(test, feature = "test-support"))]
pub struct FakeLanguageServerEntry {
    pub capabilities: lsp::ServerCapabilities,
    pub initializer: Option<Box<dyn 'static + Send + Sync + Fn(&mut lsp::FakeLanguageServer)>>,
    pub tx: futures::channel::mpsc::UnboundedSender<lsp::FakeLanguageServer>,
    pub _server: Option<lsp::FakeLanguageServer>,
}

enum AvailableGrammar {
    Native(tree_sitter::Language),
    Loaded(#[allow(unused)] PathBuf, tree_sitter::Language),
    Loading(
        #[allow(unused)] PathBuf,
        Vec<oneshot::Sender<Result<tree_sitter::Language, Arc<anyhow::Error>>>>,
    ),
    Unloaded(PathBuf),
    LoadFailed(Arc<anyhow::Error>),
}

#[derive(Debug)]
pub struct LanguageNotFound;

impl std::fmt::Display for LanguageNotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "language not found")
    }
}

type ServerStatus = (Option<EntityId>, LanguageServerName, BinaryStatus);

#[derive(Clone, Default)]
struct ServerStatusSender {
    state: Arc<Mutex<ServerStatusSenderState>>,
}

#[derive(Default)]
struct ServerStatusSenderState {
    next_subscription_id: usize,
    txs: HashMap<usize, mpsc::UnboundedSender<ServerStatus>>,
}

pub struct LoadedLanguage {
    pub config: LanguageConfig,
    pub queries: LanguageQueries,
    pub toolchain_provider: Option<Arc<dyn ToolchainLister>>,
    pub manifest_name: Option<ManifestName>,
}

pub type LanguageLoader =
    Arc<dyn Fn() -> BoxFuture<'static, Result<LoadedLanguage>> + Send + Sync + 'static>;

impl LanguageRegistry {
    pub fn new(executor: BackgroundExecutor) -> Self {
        let this = Self {
            state: RwLock::new(LanguageRegistryState {
                next_language_server_id: 0,
                languages: Vec::new(),
                available_languages: AvailableLanguages::default(),
                grammars: Default::default(),
                language_settings: Default::default(),
                loading_languages: Default::default(),
                lsp_adapters: Default::default(),
                all_lsp_adapters: Default::default(),
                available_lsp_adapters: HashMap::default(),
                server_activation_rules: HashMap::default(),
                server_project_packages: HashMap::default(),
                server_project_fits: HashMap::default(),
                subscription: watch::channel(),
                theme: Default::default(),
                version: 0,
                reload_count: 0,

                #[cfg(any(test, feature = "test-support"))]
                fake_server_entries: Default::default(),
            }),
            language_server_download_dir: None,
            lsp_binary_status_tx: Default::default(),
            #[cfg(any(test, feature = "test-support"))]
            name_or_extension_lookups: Default::default(),
            executor,
        };
        this.add(PLAIN_TEXT.clone());
        this
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn test(executor: BackgroundExecutor) -> Self {
        let mut this = Self::new(executor);
        this.language_server_download_dir = Some(Path::new("/the-download-dir").into());
        this
    }

    /// Clears out all of the loaded languages and reload them from scratch.
    pub fn reload(&self) {
        self.state.write().reload();
    }

    /// Reorders the list of language servers for the given language.
    ///
    /// Uses the provided list of ordered [`CachedLspAdapters`] as the desired order.
    ///
    /// Any existing language servers not present in `ordered_lsp_adapters` will be
    /// appended to the end.
    pub fn reorder_language_servers(
        &self,
        language: &LanguageName,
        ordered_lsp_adapters: Vec<Arc<CachedLspAdapter>>,
    ) {
        self.state
            .write()
            .reorder_language_servers(language, ordered_lsp_adapters);
    }

    /// Removes the specified languages and grammars from the registry.
    pub fn remove_languages(
        &self,
        languages_to_remove: &[LanguageName],
        grammars_to_remove: &[Arc<str>],
    ) {
        self.state
            .write()
            .remove_languages(languages_to_remove, grammars_to_remove)
    }

    pub fn remove_lsp_adapter(&self, language_name: &LanguageName, name: &LanguageServerName) {
        let mut state = self.state.write();
        if let Some(adapters) = state.lsp_adapters.get_mut(language_name) {
            adapters.retain(|adapter| &adapter.name != name)
        }
        state.all_lsp_adapters.remove(name);
        state.available_lsp_adapters.remove(name);

        state.version += 1;
        state.reload_count += 1;
        *state.subscription.0.borrow_mut() = ();
    }

    #[cfg(any(feature = "test-support", test))]
    pub fn register_test_language(&self, config: LanguageConfig) {
        self.register_language(
            config.name.clone(),
            config.grammar.clone(),
            config.matcher.clone(),
            config.hidden,
            None,
            Arc::new(move || {
                let config = config.clone();
                async move {
                    Ok(LoadedLanguage {
                        config,
                        queries: Default::default(),
                        toolchain_provider: None,
                        manifest_name: None,
                    })
                }
                .boxed()
            }),
        )
    }

    /// Registers an available language server adapter.
    ///
    /// The language server is registered under the language server name, but
    /// not bound to a particular language.
    ///
    /// When a language wants to load this particular language server, it will
    /// invoke the `load` function.
    pub fn register_available_lsp_adapter(
        &self,
        name: LanguageServerName,
        adapter: Arc<dyn LspAdapter>,
    ) {
        let mut state = self.state.write();

        if adapter.is_extension()
            && let Some(existing_adapter) = state.all_lsp_adapters.get(&name)
            && !existing_adapter.adapter.is_extension()
        {
            log::warn!(
                "not registering extension-provided language server {name:?}, since a builtin language server exists with that name",
            );
            return;
        }

        state.available_lsp_adapters.insert(
            name,
            Arc::new(move || CachedLspAdapter::new(adapter.clone())),
        );
    }

    /// Loads the language server adapter for the language server with the given name.
    pub fn load_available_lsp_adapter(
        &self,
        name: &LanguageServerName,
    ) -> Option<Arc<CachedLspAdapter>> {
        let state = self.state.read();
        let load_lsp_adapter = state.available_lsp_adapters.get(name)?;

        Some(load_lsp_adapter())
    }

    /// Checks if a language server adapter with the given name is available to be loaded.
    pub fn is_lsp_adapter_available(&self, name: &LanguageServerName) -> bool {
        let state = self.state.read();
        state.available_lsp_adapters.contains_key(name)
    }

    /// Returns the names of all available LSP adapters (registered via `register_available_lsp_adapter`).
    /// These are adapters that are not bound to a specific language but can be enabled via settings.
    pub fn available_lsp_adapter_names(&self) -> Vec<LanguageServerName> {
        self.state
            .read()
            .available_lsp_adapters
            .keys()
            .cloned()
            .collect()
    }

    pub fn register_server_activation(&self, name: LanguageServerName, rule: ServerActivationRule) {
        self.state
            .write()
            .server_activation_rules
            .insert(name, Arc::new(rule));
    }

    pub fn server_activation_rule(
        &self,
        name: &LanguageServerName,
    ) -> Option<Arc<ServerActivationRule>> {
        self.state.read().server_activation_rules.get(name).cloned()
    }

    /// Names the npm packages a project installs to pin the server's version, nearest first,
    /// as Node resolves them. Folders that resolve different versions never share a server.
    pub fn register_server_project_packages(&self, name: LanguageServerName, packages: &[&str]) {
        self.state.write().server_project_packages.insert(
            name,
            packages.iter().map(|package| package.to_string()).collect(),
        );
    }

    pub fn server_project_packages(&self, name: &LanguageServerName) -> Arc<[String]> {
        self.state
            .read()
            .server_project_packages
            .get(name)
            .cloned()
            .unwrap_or_else(|| Arc::from([]))
    }

    /// Lets the project decide whether the server serves each folder, and which installation of
    /// it runs there; it replaces the server's project packages.
    pub fn register_server_project_fit(
        &self,
        name: LanguageServerName,
        fit: Arc<dyn ServerProjectFit>,
    ) {
        self.state.write().server_project_fits.insert(name, fit);
    }

    pub fn server_project_fit(
        &self,
        name: &LanguageServerName,
    ) -> Option<Arc<dyn ServerProjectFit>> {
        self.state.read().server_project_fits.get(name).cloned()
    }

    pub fn server_activation_rules(&self) -> Vec<(LanguageServerName, Arc<ServerActivationRule>)> {
        self.state
            .read()
            .server_activation_rules
            .iter()
            .map(|(name, rule)| (name.clone(), rule.clone()))
            .collect()
    }

    pub fn register_lsp_adapter(&self, language_name: LanguageName, adapter: Arc<dyn LspAdapter>) {
        let mut state = self.state.write();

        if adapter.is_extension()
            && let Some(existing_adapter) = state.all_lsp_adapters.get(&adapter.name())
            && !existing_adapter.adapter.is_extension()
        {
            log::warn!(
                "not registering extension-provided language server {:?} for language {language_name:?}, since a builtin language server exists with that name",
                adapter.name(),
            );
            return;
        }

        let cached = CachedLspAdapter::new(adapter);
        state
            .lsp_adapters
            .entry(language_name)
            .or_default()
            .push(cached.clone());
        state
            .all_lsp_adapters
            .insert(cached.name.clone(), cached.clone());
        state.version += 1;
        *state.subscription.0.borrow_mut() = ();
    }

    /// Register a fake language server and adapter
    /// The returned channel receives a new instance of the language server every time it is started
    #[cfg(any(feature = "test-support", test))]
    pub fn register_fake_lsp(
        &self,
        language_name: impl Into<LanguageName>,
        mut adapter: crate::FakeLspAdapter,
    ) -> futures::channel::mpsc::UnboundedReceiver<lsp::FakeLanguageServer> {
        let adapter_name = LanguageServerName(adapter.name.into());
        let capabilities = adapter.capabilities.clone();
        let initializer = adapter.initializer.take();
        self.register_fake_lsp_adapter(language_name, adapter);
        self.register_fake_lsp_server(adapter_name, capabilities, initializer)
    }

    /// Register a fake lsp adapter (without the language server)
    #[cfg(any(feature = "test-support", test))]
    pub fn register_fake_lsp_adapter(
        &self,
        language_name: impl Into<LanguageName>,
        adapter: crate::FakeLspAdapter,
    ) {
        let language_name = language_name.into();
        let mut state = self.state.write();
        let cached_adapter = CachedLspAdapter::new(Arc::new(adapter));
        state
            .lsp_adapters
            .entry(language_name)
            .or_default()
            .push(cached_adapter.clone());
        state
            .all_lsp_adapters
            .insert(cached_adapter.name(), cached_adapter);
        state.version += 1;
        *state.subscription.0.borrow_mut() = ();
    }

    /// Register a fake language server (without the adapter)
    /// The returned channel receives a new instance of the language server every time it is started
    #[cfg(any(feature = "test-support", test))]
    pub fn register_fake_lsp_server(
        &self,
        lsp_name: LanguageServerName,
        capabilities: lsp::ServerCapabilities,
        initializer: Option<Box<dyn Fn(&mut lsp::FakeLanguageServer) + Send + Sync>>,
    ) -> futures::channel::mpsc::UnboundedReceiver<lsp::FakeLanguageServer> {
        let (servers_tx, servers_rx) = futures::channel::mpsc::unbounded();
        self.state.write().fake_server_entries.insert(
            lsp_name,
            FakeLanguageServerEntry {
                tx: servers_tx,
                capabilities,
                initializer,
                _server: None,
            },
        );
        servers_rx
    }

    #[cfg(any(feature = "test-support", test))]
    pub fn register_fake_available_lsp_adapter(
        &self,
        name: impl Into<LanguageServerName>,
        adapter: crate::FakeLspAdapter,
    ) {
        let name = name.into();
        let adapter = Arc::new(adapter);
        let mut state = self.state.write();
        state.available_lsp_adapters.insert(
            name,
            Arc::new(move || CachedLspAdapter::new(adapter.clone())),
        );
    }

    #[cfg(any(feature = "test-support", test))]
    pub fn has_fake_lsp_server(&self, lsp_name: &LanguageServerName) -> bool {
        self.state.read().fake_server_entries.contains_key(lsp_name)
    }

    /// Adds a language to the registry, which can be loaded if needed.
    pub fn register_language(
        &self,
        name: LanguageName,
        grammar_name: Option<Arc<str>>,
        matcher: Arc<LanguageMatcher>,
        hidden: bool,
        manifest_name: Option<ManifestName>,
        load: LanguageLoader,
    ) {
        self.register_language_with_origin(
            name,
            grammar_name,
            matcher,
            hidden,
            manifest_name,
            load,
            LanguageOrigin::Native,
        );
    }

    /// Registers a built-in language that an extension providing a language with the same name
    /// replaces for as long as it is installed.
    pub fn register_replaceable_language(
        &self,
        name: LanguageName,
        grammar_name: Option<Arc<str>>,
        matcher: Arc<LanguageMatcher>,
        hidden: bool,
        manifest_name: Option<ManifestName>,
        load: LanguageLoader,
    ) {
        self.register_language_with_origin(
            name,
            grammar_name,
            matcher,
            hidden,
            manifest_name,
            load,
            LanguageOrigin::Replaceable,
        );
    }

    pub fn register_extension_language(
        &self,
        name: LanguageName,
        grammar_name: Option<Arc<str>>,
        matcher: Arc<LanguageMatcher>,
        hidden: bool,
        manifest_name: Option<ManifestName>,
        load: LanguageLoader,
    ) -> bool {
        self.register_language_with_origin(
            name,
            grammar_name,
            matcher,
            hidden,
            manifest_name,
            load,
            LanguageOrigin::Extension,
        )
    }

    fn register_language_with_origin(
        &self,
        name: LanguageName,
        grammar_name: Option<Arc<str>>,
        matcher: Arc<LanguageMatcher>,
        hidden: bool,
        manifest_name: Option<ManifestName>,
        load: LanguageLoader,
        origin: LanguageOrigin,
    ) -> bool {
        let state = &mut *self.state.write();

        let Some(was_loaded) = state.available_languages.register(
            name.clone(),
            grammar_name,
            matcher,
            hidden,
            manifest_name,
            load,
            origin,
        ) else {
            log::warn!(
                "not registering extension language {name}: a language with this name is already registered outside of extensions"
            );
            return false;
        };
        if was_loaded {
            state.languages.retain(|language| language.name() != name);
        }

        state.version += 1;
        state.reload_count += 1;
        *state.subscription.0.borrow_mut() = ();
        true
    }

    /// Adds grammars to the registry. Language configurations reference a grammar by name. The
    /// grammar controls how the source code is parsed.
    pub fn register_native_grammars(
        &self,
        grammars: impl IntoIterator<Item = (impl Into<Arc<str>>, impl Into<tree_sitter::Language>)>,
    ) {
        self.state.write().grammars.extend(
            grammars
                .into_iter()
                .map(|(name, grammar)| (name.into(), AvailableGrammar::Native(grammar.into()))),
        );
    }

    /// Adds paths to WASM grammar files, which can be loaded if needed.
    pub fn register_wasm_grammars(&self, grammars: Vec<(Arc<str>, PathBuf)>) {
        if grammars.is_empty() {
            return;
        }

        let mut state = self.state.write();
        for (name, path) in grammars {
            if let Some(AvailableGrammar::Native(_)) = state.grammars.get(&name) {
                log::warn!(
                    "not registering extension grammar {name}: a native grammar with this name is already registered"
                );
                continue;
            }
            state
                .grammars
                .insert(name, AvailableGrammar::Unloaded(path));
        }
        state.version += 1;
        state.reload_count += 1;
        *state.subscription.0.borrow_mut() = ();
    }

    pub fn language_settings(&self) -> AllLanguageSettingsContent {
        self.state.read().language_settings.clone()
    }

    pub fn language_names(&self) -> Vec<LanguageName> {
        let state = self.state.read();
        let mut result = state.available_languages.unloaded_language_names();
        result.extend(
            state
                .languages
                .iter()
                .map(|language| language.config.name.clone()),
        );
        result.sort_unstable_by_key(|language_name| language_name.as_ref().to_lowercase());
        result
    }

    pub fn grammar_names(&self) -> Vec<Arc<str>> {
        let state = self.state.read();
        let mut result = state.grammars.keys().cloned().collect::<Vec<_>>();
        result.sort_unstable_by_key(|grammar_name| grammar_name.to_lowercase());
        result
    }

    /// Add a pre-loaded language to the registry.
    pub fn add(&self, language: Arc<Language>) {
        let mut state = self.state.write();
        state.available_languages.add(AvailableLanguage {
            id: language.id,
            name: language.name(),
            grammar: language.config.grammar.clone(),
            matcher: language.config.matcher.clone(),
            hidden: language.config.hidden,
            manifest_name: None,
            load: Arc::new(|| futures::future::ready(Err(anyhow!("already loaded"))).boxed()),
            loaded: true,
            origin: LanguageOrigin::Native,
            replaced: None,
        });
        state.add(language);
    }

    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.state.read().subscription.1.clone()
    }

    /// Returns the number of times that the registry has been changed,
    /// by adding languages or reloading.
    pub fn version(&self) -> usize {
        self.state.read().version
    }

    /// Returns the number of times that the registry has been reloaded.
    pub fn reload_count(&self) -> usize {
        self.state.read().reload_count
    }

    pub fn set_theme(&self, theme: Arc<Theme>) {
        let mut state = self.state.write();
        state.theme = Some(theme.clone());
        for language in &state.languages {
            language.set_theme(theme.syntax());
        }
    }

    pub fn set_language_server_download_dir(&mut self, path: impl Into<Arc<Path>>) {
        self.language_server_download_dir = Some(path.into());
    }

    pub fn language_for_name(
        self: &Arc<Self>,
        name: &str,
    ) -> impl Future<Output = Result<Arc<Language>>> + use<> {
        let language_id = self.state.read().available_languages.find_by_name(name);
        let rx = self.get_or_load_language(language_id);
        async move { rx.await? }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn language_name_for_id(&self, id: LanguageId) -> Option<LanguageName> {
        self.state.read().available_languages.name_for_id(id)
    }

    pub fn language_name_for_extension(self: &Arc<Self>, extension: &str) -> Option<LanguageName> {
        self.state
            .try_read()
            .and_then(|state| state.available_languages.find_name_by_extension(extension))
    }

    pub fn language_for_name_or_extension(
        self: &Arc<Self>,
        string: &str,
    ) -> impl Future<Output = Result<Arc<Language>>> {
        #[cfg(any(test, feature = "test-support"))]
        self.name_or_extension_lookups
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let language_id = self
            .state
            .read()
            .available_languages
            .find_by_name_or_extension(string);
        let rx = self.get_or_load_language(language_id);
        async move { rx.await? }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn name_or_extension_lookups(&self) -> usize {
        self.name_or_extension_lookups
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn is_highlight_only(&self, name: &LanguageName) -> bool {
        self.state.read().available_languages.origin(name) == Some(LanguageOrigin::Replaceable)
    }

    pub fn available_language_for_name(self: &Arc<Self>, name: &str) -> Option<AvailableLanguage> {
        let state = self.state.read();
        state.available_languages.find_by_exact_name(name)
    }

    /// Look up a language by its modeline name (vim filetype or emacs mode).
    ///
    /// This performs a case-insensitive match against:
    /// 1. Explicit modeline aliases defined in the language config
    /// 2. The language's grammar name
    /// 3. The language name itself
    pub fn available_language_for_modeline_name(
        self: &Arc<Self>,
        modeline_name: &str,
    ) -> Option<AvailableLanguage> {
        self.state
            .read()
            .available_languages
            .find_by_modeline_name(modeline_name)
    }

    pub fn language_for_file(
        self: &Arc<Self>,
        file: &Arc<dyn File>,
        content: Option<&Rope>,
        cx: &App,
    ) -> Option<LanguageId> {
        let user_file_types = all_language_settings(Some(file), cx);

        self.language_for_file_internal(
            &file.full_path(cx),
            content,
            Some(&user_file_types.file_types),
        )
    }

    pub fn language_for_file_path(self: &Arc<Self>, path: &Path) -> Option<LanguageId> {
        self.language_for_file_internal(path, None, None)
    }

    #[ztracing::instrument(skip_all)]
    pub fn load_language_for_file_path<'a>(
        self: &Arc<Self>,
        path: &'a Path,
    ) -> impl Future<Output = Result<Arc<Language>>> + 'a {
        let language = self.language_for_file_path(path);

        let this = self.clone();
        async move {
            if let Some(language_id) = language {
                this.load_language(language_id).await?
            } else {
                Err(anyhow!(LanguageNotFound))
            }
        }
    }

    fn language_for_file_internal(
        self: &Arc<Self>,
        path: &Path,
        content: Option<&Rope>,
        user_file_types: Option<&FxHashMap<Arc<str>, (GlobSet, Vec<String>)>>,
    ) -> Option<LanguageId> {
        self.state
            .read()
            .available_languages
            .find_for_file(path, content, user_file_types)
    }

    #[ztracing::instrument(skip_all)]
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    pub fn load_language(
        self: &Arc<Self>,
        language_id: LanguageId,
    ) -> oneshot::Receiver<Result<Arc<Language>>> {
        let (tx, rx) = oneshot::channel();

        let mut state = self.state.write();

        // If the language is already loaded, resolve with it immediately.
        for loaded_language in state.languages.iter() {
            if loaded_language.id == language_id {
                tx.send(Ok(loaded_language.clone())).unwrap();
                return rx;
            }
        }

        let Some(available_language) = state.available_languages.get_language(language_id) else {
            tx.send(Err(anyhow!(LanguageNotFound))).ok();
            return rx;
        };

        let (language_name, language_load) = (
            available_language.name.clone(),
            available_language.load.clone(),
        );

        match state.loading_languages.entry(language_id) {
            // If the language is already being loaded, then add this
            // channel to a list that will be sent to when the load completes.
            hash_map::Entry::Occupied(mut entry) => entry.get_mut().push(tx),

            // Otherwise, start loading the language.
            hash_map::Entry::Vacant(entry) => {
                let this = self.clone();

                self.executor
                    .spawn(async move {
                        let language = async {
                            let loaded_language = (language_load)().await?;
                            if let Some(grammar) = loaded_language.config.grammar.clone() {
                                let grammar = Some(this.get_or_load_grammar(grammar).await?);

                                Language::new_with_id(language_id, loaded_language.config, grammar)
                                    .with_toolchain_lister(loaded_language.toolchain_provider)
                                    .with_manifest(loaded_language.manifest_name)
                                    .with_queries(loaded_language.queries)
                            } else {
                                Ok(
                                    Language::new_with_id(
                                        language_id,
                                        loaded_language.config,
                                        None,
                                    )
                                    .with_manifest(loaded_language.manifest_name)
                                    .with_toolchain_lister(loaded_language.toolchain_provider),
                                )
                            }
                        }
                        .await;

                        let language = language.map(Arc::new);
                        if let Err(error) = &language {
                            log::error!("failed to load language {language_name}:\n{error:?}");
                        }
                        let stale_txs = {
                            let mut state = this.state.write();
                            let is_current = state
                                .available_languages
                                .get_language(language_id)
                                .is_some();
                            if is_current {
                                if let Ok(language) = &language {
                                    state.add(language.clone());
                                }
                                state.mark_language_loaded(language_id);
                                if let Some(txs) = state.loading_languages.remove(&language_id) {
                                    for tx in txs {
                                        #[expect(clippy::let_underscore_must_use, reason = "The error has to be handled")]
                                        let _ = tx.send(match &language {
                                            Ok(language) => Ok(language.clone()),
                                            Err(error) => Err(anyhow!(
                                                "failed to load language {language_name}: {error}"
                                            )),
                                        });
                                    }
                                }
                                None
                            } else {
                                let txs = state
                                    .loading_languages
                                    .remove(&language_id)
                                    .unwrap_or_default();
                                let replacement_id = state
                                    .available_languages
                                    .find_by_exact_name(language_name.0.as_ref())
                                    .map(|language| language.id());
                                Some((txs, replacement_id))
                            }
                        };
                        if let Some((txs, replacement_id)) = stale_txs
                            && !txs.is_empty()
                        {
                            match replacement_id {
                                Some(replacement_id) => {
                                    let result = match this.load_language(replacement_id).await {
                                        Ok(result) => result,
                                        Err(_) => Err(anyhow!(LanguageNotFound)),
                                    };
                                    match result {
                                        Ok(replacement_language) => {
                                            for tx in txs {
                                                #[expect(clippy::let_underscore_must_use, reason = "The error has to be handled")]
                                                let _ = tx.send(Ok(replacement_language.clone()));
                                            }
                                        }
                                        Err(error) => {
                                            let message = format!("{error:#}");
                                            for tx in txs {
                                                #[expect(clippy::let_underscore_must_use, reason = "The error has to be handled")]
                                                let _ = tx.send(Err(anyhow!(
                                                    "failed to load language {language_name}: {message}"
                                                )));
                                            }
                                        }
                                    }
                                }
                                None => {
                                    for tx in txs {
                                        #[expect(clippy::let_underscore_must_use, reason = "The error has to be handled")]
                                        let _ = tx.send(Err(anyhow!(LanguageNotFound)));
                                    }
                                }
                            }
                        }
                    })
                    .detach();

                entry.insert(vec![tx]);
            }
        }

        drop(state);
        rx
    }

    #[ztracing::instrument(skip_all)]
    fn get_or_load_language(
        self: &Arc<Self>,
        language_id: Option<LanguageId>,
    ) -> oneshot::Receiver<Result<Arc<Language>>> {
        let Some(language_id) = language_id else {
            let (tx, rx) = oneshot::channel();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "The error has to be handled"
            )]
            let _ = tx.send(Err(anyhow!(LanguageNotFound)));
            return rx;
        };

        self.load_language(language_id)
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn get_or_load_grammar(
        self: &Arc<Self>,
        name: Arc<str>,
    ) -> impl Future<Output = Result<tree_sitter::Language>> {
        let span = ztracing::debug_span!("get_or_load_grammar", name = &*name.clone());
        let _enter = span.enter();
        let (tx, rx) = oneshot::channel();
        let mut state = self.state.write();

        if let Some(grammar) = state.grammars.get_mut(name.as_ref()) {
            match grammar {
                AvailableGrammar::LoadFailed(error) => {
                    tx.send(Err(error.clone())).ok();
                }
                AvailableGrammar::Native(grammar) | AvailableGrammar::Loaded(_, grammar) => {
                    tx.send(Ok(grammar.clone())).ok();
                }
                AvailableGrammar::Loading(_, txs) => {
                    txs.push(tx);
                }
                AvailableGrammar::Unloaded(wasm_path) => {
                    log::trace!("start loading grammar {name:?}");
                    let this = self.clone();
                    let wasm_path = wasm_path.clone();
                    *grammar = AvailableGrammar::Loading(wasm_path.clone(), vec![tx]);
                    self.executor
                        .spawn(futures::future::lazy(move |_| {
                            let grammar_result = maybe!({
                                let wasm_bytes = std::fs::read(&wasm_path)?;
                                let grammar_name = wasm_path
                                    .file_stem()
                                    .and_then(OsStr::to_str)
                                    .context("invalid grammar filename")?;
                                anyhow::Ok(with_parser(|parser| {
                                    let mut store = parser.take_wasm_store().unwrap();
                                    let grammar = store.load_language(grammar_name, &wasm_bytes);
                                    parser.set_wasm_store(store).unwrap();
                                    grammar
                                })?)
                            })
                            .map_err(Arc::new);

                            let value = match &grammar_result {
                                Ok(grammar) => AvailableGrammar::Loaded(wasm_path, grammar.clone()),
                                Err(error) => AvailableGrammar::LoadFailed(error.clone()),
                            };

                            log::trace!("finish loading grammar {name:?}");
                            let old_value = this.state.write().grammars.insert(name, value);
                            if let Some(AvailableGrammar::Loading(_, txs)) = old_value {
                                for tx in txs {
                                    tx.send(grammar_result.clone()).ok();
                                }
                            }
                        }))
                        .detach();
                }
            }
        } else {
            tx.send(Err(Arc::new(anyhow!("no such grammar {name}"))))
                .ok();
        }

        async move { rx.await?.map_err(|e| anyhow!(e)) }
    }

    pub fn to_vec(&self) -> Vec<Arc<Language>> {
        self.state.read().languages.to_vec()
    }

    pub fn lsp_adapters(&self, language_name: &LanguageName) -> Vec<Arc<CachedLspAdapter>> {
        self.state
            .read()
            .lsp_adapters
            .get(language_name)
            .cloned()
            .unwrap_or_default()
    }

    pub fn lsp_adapter(
        &self,
        language_name: &LanguageName,
        server_name: &LanguageServerName,
    ) -> Option<Arc<CachedLspAdapter>> {
        self.state
            .read()
            .lsp_adapters
            .get(language_name)?
            .iter()
            .find(|adapter| adapter.name() == *server_name)
            .cloned()
    }

    pub fn all_lsp_adapters(&self) -> Vec<Arc<CachedLspAdapter>> {
        self.state
            .read()
            .all_lsp_adapters
            .values()
            .cloned()
            .collect()
    }

    pub fn adapter_for_name(&self, name: &LanguageServerName) -> Option<Arc<CachedLspAdapter>> {
        self.state.read().all_lsp_adapters.get(name).cloned()
    }

    pub fn update_lsp_binary_status(&self, server_name: LanguageServerName, status: BinaryStatus) {
        self.lsp_binary_status_tx.send(None, server_name, status);
    }

    pub fn update_lsp_binary_status_for_entity(
        &self,
        source: EntityId,
        server_name: LanguageServerName,
        status: BinaryStatus,
    ) {
        self.lsp_binary_status_tx
            .send(Some(source), server_name, status);
    }

    pub fn next_language_server_id(&self) -> LanguageServerId {
        self.state.write().next_language_server_id()
    }

    pub fn language_server_download_dir(&self, name: &LanguageServerName) -> Option<Arc<Path>> {
        self.language_server_download_dir
            .as_ref()
            .map(|dir| Arc::from(dir.join(name.0.as_ref())))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn create_fake_language_server(
        &self,
        server_id: LanguageServerId,
        name: &LanguageServerName,
        binary: lsp::LanguageServerBinary,
        cx: &mut gpui::AsyncApp,
    ) -> Option<lsp::LanguageServer> {
        let mut state = self.state.write();
        let fake_entry = state.fake_server_entries.get_mut(name)?;

        let (server, mut fake_server) = lsp::FakeLanguageServer::new(
            server_id,
            binary,
            name.0.to_string(),
            fake_entry.capabilities.clone(),
            cx,
        );
        fake_entry._server = Some(fake_server.clone());

        if let Some(initializer) = &fake_entry.initializer {
            initializer(&mut fake_server);
        }

        // Emit synchronously so tests can reliably observe server creation even if the LSP startup
        // task hasn't progressed to initialization yet.
        fake_entry.tx.unbounded_send(fake_server).ok();

        Some(server)
    }

    pub fn language_server_binary_statuses(
        &self,
    ) -> (
        mpsc::UnboundedReceiver<(Option<EntityId>, LanguageServerName, BinaryStatus)>,
        Subscription,
    ) {
        self.lsp_binary_status_tx.subscribe()
    }
}

impl LanguageRegistryState {
    fn next_language_server_id(&mut self) -> LanguageServerId {
        LanguageServerId(post_inc(&mut self.next_language_server_id))
    }

    fn add(&mut self, language: Arc<Language>) {
        if let Some(theme) = self.theme.as_ref() {
            language.set_theme(theme.syntax());
        }
        self.language_settings.languages.0.insert(
            language.name().0.to_string(),
            LanguageSettingsContent {
                tab_size: language.config.tab_size,
                hard_tabs: language.config.hard_tabs,
                soft_wrap: language.config.soft_wrap.map(crate::to_settings_soft_wrap),
                auto_indent_on_paste: language.config.auto_indent_on_paste,
                ..Default::default()
            },
        );
        self.languages.push(language);
        self.version += 1;
        *self.subscription.0.borrow_mut() = ();
    }

    fn reload(&mut self) {
        self.languages.clear();
        self.version += 1;
        self.reload_count += 1;
        self.available_languages.mark_all_unloaded();
        *self.subscription.0.borrow_mut() = ();
    }

    /// Reorders the list of language servers for the given language.
    ///
    /// Uses the provided list of ordered [`CachedLspAdapters`] as the desired order.
    ///
    /// Any existing language servers not present in `ordered_lsp_adapters` will be
    /// appended to the end.
    fn reorder_language_servers(
        &mut self,
        language_name: &LanguageName,
        ordered_lsp_adapters: Vec<Arc<CachedLspAdapter>>,
    ) {
        let Some(lsp_adapters) = self.lsp_adapters.get_mut(language_name) else {
            return;
        };

        let ordered_lsp_adapter_ids = ordered_lsp_adapters
            .iter()
            .map(|lsp_adapter| lsp_adapter.name.clone())
            .collect::<HashSet<_>>();

        let mut new_lsp_adapters = ordered_lsp_adapters;
        for adapter in lsp_adapters.iter() {
            if !ordered_lsp_adapter_ids.contains(&adapter.name) {
                new_lsp_adapters.push(adapter.clone());
            }
        }

        *lsp_adapters = new_lsp_adapters;
    }

    fn remove_languages(
        &mut self,
        languages_to_remove: &[LanguageName],
        grammars_to_remove: &[Arc<str>],
    ) {
        if languages_to_remove.is_empty() && grammars_to_remove.is_empty() {
            return;
        }

        let removed_languages = self
            .available_languages
            .remove_extension_languages(languages_to_remove);
        self.languages
            .retain(|language| !removed_languages.contains(&language.name()));
        self.grammars.retain(|name, grammar| {
            !grammars_to_remove.contains(name) || matches!(grammar, AvailableGrammar::Native(_))
        });
        self.version += 1;
        self.reload_count += 1;
        *self.subscription.0.borrow_mut() = ();
    }

    /// Mark the given language as having been loaded, so that the
    /// language registry won't try to load it again.
    fn mark_language_loaded(&mut self, id: LanguageId) {
        self.available_languages.mark_loaded(id);
    }
}

impl ServerStatusSender {
    fn subscribe(&self) -> (mpsc::UnboundedReceiver<ServerStatus>, Subscription) {
        let (tx, rx) = mpsc::unbounded();
        let subscription_id = {
            let mut state = self.state.lock();
            let subscription_id = post_inc(&mut state.next_subscription_id);
            state.txs.insert(subscription_id, tx);
            subscription_id
        };
        let state = self.state.clone();
        let subscription = Subscription::new(move || {
            state.lock().txs.remove(&subscription_id);
        });
        (rx, subscription)
    }

    fn send(&self, source: Option<EntityId>, name: LanguageServerName, status: BinaryStatus) {
        let mut state = self.state.lock();
        state.txs.retain(|_, tx| {
            tx.unbounded_send((source, name.clone(), status.clone()))
                .is_ok()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeLspAdapter;
    use fs::Fs;
    use util::rel_path::RelPath;

    #[test]
    fn dropping_server_status_subscription_unregisters_sender() {
        let sender = ServerStatusSender::default();
        let (_receiver, subscription) = sender.subscribe();
        assert_eq!(sender.state.lock().txs.len(), 1);

        drop(subscription);
        assert!(sender.state.lock().txs.is_empty());
    }

    fn test_config(name: &str, suffixes: &[&str]) -> LanguageConfig {
        LanguageConfig {
            name: LanguageName::new(name),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: suffixes.iter().map(|suffix| suffix.to_string()).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn loader(config: LanguageConfig) -> LanguageLoader {
        Arc::new(move || {
            let config = config.clone();
            Box::pin(async move {
                Ok(LoadedLanguage {
                    config,
                    queries: Default::default(),
                    toolchain_provider: None,
                    manifest_name: None,
                })
            })
        })
    }

    fn register_extension(registry: &LanguageRegistry, config: LanguageConfig) -> bool {
        let name = config.name.clone();
        let matcher = config.matcher.clone();
        let hidden = config.hidden;
        registry.register_extension_language(name, None, matcher, hidden, None, loader(config))
    }

    fn fake_adapter(name: &'static str) -> Arc<FakeLspAdapter> {
        Arc::new(FakeLspAdapter {
            name,
            ..Default::default()
        })
    }

    #[gpui::test]
    fn new_registry_starts_with_plain_text(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        assert!(
            registry
                .language_names()
                .contains(&LanguageName::new("Plain Text"))
        );
        assert!(registry.available_language_for_name("Plain Text").is_some());
        assert_eq!(registry.to_vec().len(), 1);
    }

    #[gpui::test]
    fn registering_test_language_increments_version_and_lists_name(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.register_test_language(test_config("Test", &["tst"]));
        assert!(registry.version() > version);
        assert!(registry.reload_count() > reloads);
        assert!(
            registry
                .language_names()
                .contains(&LanguageName::new("Test"))
        );
        assert!(registry.available_language_for_name("Test").is_some());
        assert_eq!(registry.to_vec().len(), 1);
    }

    #[gpui::test]
    fn register_extension_language_succeeds_for_new_language(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        assert!(register_extension(
            &registry,
            test_config("Svelte", &["svelte"])
        ));
        assert!(registry.available_language_for_name("Svelte").is_some());
        assert_eq!(
            registry.language_name_for_extension("svelte"),
            Some(LanguageName::new("Svelte"))
        );
    }

    #[gpui::test]
    fn register_extension_language_rejects_existing_native_language(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Native", &["nat"]));
        let version = registry.version();
        assert!(!register_extension(
            &registry,
            test_config("Native", &["other"])
        ));
        assert_eq!(registry.version(), version);
        assert_eq!(
            registry
                .available_language_for_name("Native")
                .unwrap()
                .matcher()
                .path_suffixes,
            vec!["nat"]
        );
    }

    #[gpui::test]
    fn register_extension_language_can_replace_extension_language(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        assert!(register_extension(&registry, test_config("Ext", &["ext"])));
        assert!(register_extension(&registry, test_config("Ext", &["ext2"])));
        assert_eq!(
            registry
                .available_language_for_name("Ext")
                .unwrap()
                .matcher()
                .path_suffixes,
            vec!["ext2"]
        );
    }

    #[gpui::test]
    fn reload_clears_loaded_languages_but_keeps_registrations(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Test", &["tst"]));
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.reload();
        assert!(registry.to_vec().is_empty());
        assert!(registry.version() > version);
        assert_eq!(registry.reload_count(), reloads + 1);
        assert!(registry.available_language_for_name("Test").is_some());
    }

    #[gpui::test]
    async fn language_can_be_loaded_again_after_reload(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Reloadable", &["rld"]));
        let language = registry.language_for_name("Reloadable").await.unwrap();
        assert_eq!(language.name(), LanguageName::new("Reloadable"));
        assert_eq!(registry.to_vec().len(), 2);

        registry.reload();
        assert!(registry.to_vec().is_empty());

        let language = registry.language_for_name("Reloadable").await.unwrap();
        assert_eq!(language.name(), LanguageName::new("Reloadable"));
        assert_eq!(registry.to_vec().len(), 1);
    }

    #[gpui::test]
    async fn language_for_name_returns_error_for_unknown_name(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        let error = registry
            .language_for_name("Does Not Exist")
            .await
            .err()
            .expect("unknown language must error");
        assert!(error.to_string().contains("language not found"));
    }

    #[gpui::test]
    async fn language_for_name_finds_plain_text(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        let language = registry.language_for_name("Plain Text").await.unwrap();
        assert_eq!(language.name(), LanguageName::new("Plain Text"));
    }

    #[gpui::test]
    async fn language_for_name_or_extension_matches_suffix(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Sample", &["smp"]));
        let by_name = registry
            .language_for_name_or_extension("Sample")
            .await
            .unwrap();
        assert_eq!(by_name.name(), LanguageName::new("Sample"));
        let by_extension = registry
            .language_for_name_or_extension("SMP")
            .await
            .unwrap();
        assert_eq!(by_extension.name(), LanguageName::new("Sample"));
    }

    #[gpui::test]
    async fn language_for_name_or_extension_errors_for_unknown(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        assert!(
            registry
                .language_for_name_or_extension("nope")
                .await
                .is_err()
        );
    }

    #[gpui::test]
    fn available_language_lookup_by_name_and_extension(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Sample", &["smp"]));
        assert!(registry.available_language_for_name("Sample").is_some());
        assert!(registry.available_language_for_name("sample").is_none());
        assert_eq!(
            registry.language_name_for_extension("smp"),
            Some(LanguageName::new("Sample"))
        );
        assert_eq!(registry.language_name_for_extension("other"), None);
    }

    #[gpui::test]
    fn available_language_lookup_by_modeline_alias(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(LanguageConfig {
            name: LanguageName::new("ModelineLang"),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: vec!["ml".to_string()],
                modeline_aliases: vec!["mlang".to_string()],
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(
            registry
                .available_language_for_modeline_name("MLANG")
                .unwrap()
                .name(),
            LanguageName::new("ModelineLang")
        );
        assert!(
            registry
                .available_language_for_modeline_name("unknown")
                .is_none()
        );
    }

    #[gpui::test]
    fn language_for_file_path_matches_registered_suffix(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Sample", &["smp"]));
        let id = registry.available_language_for_name("Sample").unwrap().id();
        assert_eq!(
            registry.language_for_file_path(Path::new("/project/file.smp")),
            Some(id)
        );
        assert_eq!(
            registry.language_for_file_path(Path::new("/project/file.other")),
            None
        );
    }

    #[gpui::test]
    async fn load_language_for_file_path_errors_when_unmatched(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        assert!(
            registry
                .load_language_for_file_path(Path::new("/project/file.unknown"))
                .await
                .is_err()
        );
    }

    #[gpui::test]
    async fn load_language_for_file_path_loads_matching_language(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Sample", &["smp"]));
        let language = registry
            .load_language_for_file_path(Path::new("/project/file.smp"))
            .await
            .unwrap();
        assert_eq!(language.name(), LanguageName::new("Sample"));
    }

    #[gpui::test]
    async fn load_language_with_unknown_id_errors(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        let result = registry.load_language(LanguageId::new()).await.unwrap();
        assert!(result.is_err());
    }

    #[gpui::test]
    async fn language_loaded_once_is_returned_from_registry_state(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Once", &["once"]));
        let language = registry.language_for_name("Once").await.unwrap();
        let id = language.id();
        assert_eq!(
            registry.language_name_for_id(id),
            Some(LanguageName::new("Once"))
        );
        let again = registry.load_language(id).await.unwrap().unwrap();
        assert!(Arc::ptr_eq(&language, &again));
    }

    #[gpui::test]
    fn remove_languages_with_empty_lists_is_noop(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.remove_languages(&[], &[]);
        assert_eq!(registry.version(), version);
        assert_eq!(registry.reload_count(), reloads);
    }

    #[gpui::test]
    fn remove_languages_removes_extension_languages(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        register_extension(&registry, test_config("Ext", &["ext"]));
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.remove_languages(&[LanguageName::new("Ext")], &[]);
        assert!(registry.available_language_for_name("Ext").is_none());
        assert!(registry.version() > version);
        assert_eq!(registry.reload_count(), reloads + 1);
    }

    #[gpui::test]
    fn remove_languages_does_not_remove_native_languages(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Native", &["nat"]));
        registry.remove_languages(&[LanguageName::new("Native")], &[]);
        assert!(registry.available_language_for_name("Native").is_some());
    }

    #[gpui::test]
    async fn list_of_loaded_languages_contains_added_language(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Added", &["add"]));
        let language = registry.language_for_name("Added").await;
        let loaded = registry.to_vec();
        assert!(loaded.len() >= 2);
        assert!(
            loaded
                .iter()
                .any(|loaded| loaded.name() == LanguageName::new("Added"))
        );
        assert!(language.is_ok());
    }

    #[gpui::test]
    async fn registering_same_language_twice_reloads_it(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(test_config("Twice", &["one"]));
        let first = registry.language_for_name("Twice").await.unwrap();
        registry.register_test_language(test_config("Twice", &["two"]));
        assert!(
            !registry
                .to_vec()
                .iter()
                .any(|language| language.name() == LanguageName::new("Twice"))
        );
        let second = registry.language_for_name("Twice").await.unwrap();
        assert_ne!(first.id(), second.id());
        let available = registry.available_language_for_name("Twice").unwrap();
        assert_eq!(available.matcher().path_suffixes, vec!["two"]);
    }

    #[gpui::test]
    fn grammar_names_are_sorted_case_insensitively(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let grammar: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        registry.register_native_grammars([
            ("Zeta", grammar.clone()),
            ("alpha", grammar.clone()),
            ("Beta", grammar),
        ]);
        let names = registry.grammar_names();
        let owned: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        assert_eq!(owned, vec!["alpha", "Beta", "Zeta"]);
    }

    #[gpui::test]
    fn register_native_grammars_returns_its_names(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let rust: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        let json: tree_sitter::Language = tree_sitter_json::LANGUAGE.into();
        registry.register_native_grammars([("rust", rust), ("json", json)]);
        let mut names: Vec<String> = registry
            .grammar_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["json", "rust"]);
    }

    #[gpui::test]
    fn register_empty_wasm_grammars_is_noop(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.register_wasm_grammars(Vec::new());
        assert_eq!(registry.version(), version);
        assert_eq!(registry.reload_count(), reloads);
    }

    #[gpui::test]
    fn register_wasm_grammars_lists_names(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.register_wasm_grammars(vec![
            (Arc::from("rust"), PathBuf::from("/grammars/rust.wasm")),
            (Arc::from("python"), PathBuf::from("/grammars/python.wasm")),
        ]);
        let names = registry.grammar_names();
        assert!(names.iter().any(|name| name.as_ref() == "rust"));
        assert!(names.iter().any(|name| name.as_ref() == "python"));
        assert!(registry.version() > version);
        assert_eq!(registry.reload_count(), reloads + 1);
    }

    #[gpui::test]
    fn register_wasm_grammar_does_not_replace_native_grammar(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let grammar: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        registry.register_native_grammars([("rust", grammar)]);
        registry.register_wasm_grammars(vec![(
            Arc::from("rust"),
            PathBuf::from("/grammars/rust.wasm"),
        )]);
        assert_eq!(
            registry
                .grammar_names()
                .iter()
                .filter(|name| name.as_ref() == "rust")
                .count(),
            1
        );
    }

    #[gpui::test]
    async fn language_settings_include_registered_language_content(cx: &mut gpui::TestAppContext) {
        let registry = Arc::new(LanguageRegistry::test(cx.executor()));
        registry.register_test_language(LanguageConfig {
            name: LanguageName::new("SettingsLang"),
            tab_size: Some(std::num::NonZeroU32::new(2).unwrap()),
            ..Default::default()
        });
        registry
            .language_for_name("SettingsLang")
            .await
            .expect("language should load");
        let settings = registry.language_settings();
        let entry = settings
            .languages
            .0
            .get("SettingsLang")
            .expect("language settings entry");
        assert_eq!(entry.tab_size, std::num::NonZeroU32::new(2));
        assert!(
            registry
                .language_names()
                .contains(&LanguageName::new("SettingsLang"))
        );
    }

    #[gpui::test]
    fn next_language_server_id_is_monotonic(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let first = registry.next_language_server_id();
        let second = registry.next_language_server_id();
        let third = registry.next_language_server_id();
        assert_eq!(first, LanguageServerId(0));
        assert_eq!(second, LanguageServerId(1));
        assert_eq!(third, LanguageServerId(2));
    }

    #[gpui::test]
    fn download_dir_is_none_for_new_registry(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::new(cx.executor());
        assert_eq!(
            registry.language_server_download_dir(&LanguageServerName::new_static("server")),
            None
        );
    }

    #[gpui::test]
    fn download_dir_joins_server_name_under_test_dir(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let dir = registry
            .language_server_download_dir(&LanguageServerName::new_static("rust-analyzer"))
            .expect("test registry has a download dir");
        assert_eq!(dir.as_ref(), Path::new("/the-download-dir/rust-analyzer"));
    }

    #[gpui::test]
    fn set_language_server_download_dir_overrides_directory(cx: &mut gpui::TestAppContext) {
        let mut registry = LanguageRegistry::new(cx.executor());
        registry.set_language_server_download_dir(PathBuf::from("/custom/servers"));
        let dir = registry
            .language_server_download_dir(&LanguageServerName::new_static("vtsls"))
            .expect("download dir was set");
        assert_eq!(dir.as_ref(), Path::new("/custom/servers/vtsls"));
    }

    #[gpui::test]
    fn register_lsp_adapter_associates_server_with_language(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let language = LanguageName::new("Rust");
        let version = registry.version();
        registry.register_lsp_adapter(language.clone(), fake_adapter("rust-analyzer"));
        assert!(registry.version() > version);
        assert_eq!(registry.lsp_adapters(&language).len(), 1);
        assert_eq!(
            registry.lsp_adapters(&language)[0].name(),
            LanguageServerName::new_static("rust-analyzer")
        );
        assert!(
            registry
                .lsp_adapter(&language, &LanguageServerName::new_static("rust-analyzer"))
                .is_some()
        );
        assert!(
            registry
                .lsp_adapter(&language, &LanguageServerName::new_static("other"))
                .is_none()
        );
    }

    #[gpui::test]
    fn register_lsp_adapter_updates_all_adapters(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        registry.register_lsp_adapter(LanguageName::new("Rust"), fake_adapter("rust-analyzer"));
        assert_eq!(registry.all_lsp_adapters().len(), 1);
        assert!(
            registry
                .adapter_for_name(&LanguageServerName::new_static("rust-analyzer"))
                .is_some()
        );
        assert!(
            registry
                .adapter_for_name(&LanguageServerName::new_static("missing"))
                .is_none()
        );
    }

    #[gpui::test]
    fn lsp_adapters_for_unknown_language_are_empty(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        assert!(
            registry
                .lsp_adapters(&LanguageName::new("Unknown"))
                .is_empty()
        );
    }

    #[gpui::test]
    fn remove_lsp_adapter_removes_every_registration(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let language = LanguageName::new("Rust");
        registry.register_lsp_adapter(language.clone(), fake_adapter("server-a"));
        registry.register_lsp_adapter(language.clone(), fake_adapter("server-b"));
        let version = registry.version();
        let reloads = registry.reload_count();
        registry.remove_lsp_adapter(&language, &LanguageServerName::new_static("server-a"));
        assert!(registry.version() > version);
        assert_eq!(registry.reload_count(), reloads + 1);
        assert_eq!(registry.lsp_adapters(&language).len(), 1);
        assert_eq!(
            registry.lsp_adapters(&language)[0].name(),
            LanguageServerName::new_static("server-b")
        );
        assert!(
            registry
                .adapter_for_name(&LanguageServerName::new_static("server-a"))
                .is_none()
        );
        assert!(
            registry
                .adapter_for_name(&LanguageServerName::new_static("server-b"))
                .is_some()
        );
    }

    #[gpui::test]
    fn register_and_load_available_lsp_adapter(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("available-server");
        assert!(!registry.is_lsp_adapter_available(&name));
        registry.register_available_lsp_adapter(name.clone(), fake_adapter("available-server"));
        assert!(registry.is_lsp_adapter_available(&name));
        assert!(registry.available_lsp_adapter_names().contains(&name));
        let loaded = registry
            .load_available_lsp_adapter(&name)
            .expect("adapter should load");
        assert_eq!(loaded.name(), name);
    }

    #[gpui::test]
    fn unregistered_available_lsp_adapter_is_not_found(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("missing");
        assert!(!registry.is_lsp_adapter_available(&name));
        assert!(registry.load_available_lsp_adapter(&name).is_none());
        assert!(!registry.available_lsp_adapter_names().contains(&name));
    }

    #[gpui::test]
    fn register_fake_available_lsp_adapter_is_listed(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("fake-available");
        registry.register_fake_available_lsp_adapter(
            name.clone(),
            FakeLspAdapter {
                name: "fake-available",
                ..Default::default()
            },
        );
        assert!(registry.is_lsp_adapter_available(&name));
        assert!(registry.available_lsp_adapter_names().contains(&name));
    }

    #[gpui::test]
    fn reorder_language_servers_applies_requested_order(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let language = LanguageName::new("Rust");
        registry.register_lsp_adapter(language.clone(), fake_adapter("one"));
        registry.register_lsp_adapter(language.clone(), fake_adapter("two"));
        registry.register_lsp_adapter(language.clone(), fake_adapter("three"));
        let adapters = registry.lsp_adapters(&language);
        let last = adapters[2].clone();
        registry.reorder_language_servers(&language, vec![last]);
        let names: Vec<_> = registry
            .lsp_adapters(&language)
            .iter()
            .map(|adapter| adapter.name().0.to_string())
            .collect();
        assert_eq!(names, vec!["three", "one", "two"]);
    }

    #[gpui::test]
    fn reorder_language_servers_with_empty_order_appends_existing(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let language = LanguageName::new("Rust");
        registry.register_lsp_adapter(language.clone(), fake_adapter("one"));
        registry.register_lsp_adapter(language.clone(), fake_adapter("two"));
        registry.reorder_language_servers(&language, Vec::new());
        let names: Vec<_> = registry
            .lsp_adapters(&language)
            .iter()
            .map(|adapter| adapter.name().0.to_string())
            .collect();
        assert_eq!(names, vec!["one", "two"]);
    }

    #[gpui::test]
    fn reorder_language_servers_ignores_unknown_language(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        registry.reorder_language_servers(&LanguageName::new("Unknown"), Vec::new());
        assert!(
            registry
                .lsp_adapters(&LanguageName::new("Unknown"))
                .is_empty()
        );
    }

    #[gpui::test]
    fn server_activation_rules_round_trip(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("server");
        assert!(registry.server_activation_rule(&name).is_none());
        registry.register_server_activation(
            name.clone(),
            ServerActivationRule::new(&["**/config.toml"], &[]),
        );
        let rule = registry
            .server_activation_rule(&name)
            .expect("rule was registered");
        assert!(rule.matches_workspace_file("sub/config.toml"));
        assert_eq!(registry.server_activation_rules().len(), 1);
        assert_eq!(registry.server_activation_rules()[0].0, name);
    }

    #[gpui::test]
    fn server_project_packages_round_trip(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("server");
        assert!(registry.server_project_packages(&name).is_empty());
        registry.register_server_project_packages(name.clone(), &["typescript", "oxlint"]);
        let packages = registry.server_project_packages(&name);
        assert_eq!(
            packages.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["typescript", "oxlint"]
        );
    }

    struct FixedFit(bool);

    #[async_trait::async_trait]
    impl ServerProjectFit for FixedFit {
        fn reads(&self, _: &RelPath) -> bool {
            self.0
        }

        async fn probe(&self, _: &Path, _: &[PathBuf], _: &dyn Fs) -> crate::ProjectFit {
            crate::ProjectFit {
                serves: self.0,
                installation: None,
            }
        }
    }

    #[gpui::test]
    fn server_project_fit_round_trip_and_replace(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("fit-server");
        assert!(registry.server_project_fit(&name).is_none());
        registry.register_server_project_fit(name.clone(), Arc::new(FixedFit(false)));
        let path = RelPath::from_unix_str("tsconfig.json").unwrap();
        assert!(!registry.server_project_fit(&name).unwrap().reads(path));
        registry.register_server_project_fit(name.clone(), Arc::new(FixedFit(true)));
        assert!(registry.server_project_fit(&name).unwrap().reads(path));
    }

    #[gpui::test]
    fn register_fake_lsp_server_is_tracked(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let name = LanguageServerName::new_static("fake-lsp");
        assert!(!registry.has_fake_lsp_server(&name));
        let _rx = registry.register_fake_lsp_server(name.clone(), Default::default(), None);
        assert!(registry.has_fake_lsp_server(&name));
    }

    #[gpui::test]
    fn register_fake_lsp_registers_adapter_and_server(cx: &mut gpui::TestAppContext) {
        let registry = LanguageRegistry::test(cx.executor());
        let language = LanguageName::new("FakeLang");
        let fake = FakeLspAdapter {
            name: "fake-server",
            ..Default::default()
        };
        let _rx = registry.register_fake_lsp(language.clone(), fake);
        assert_eq!(
            registry.lsp_adapters(&language)[0].name(),
            LanguageServerName::new_static("fake-server")
        );
        assert!(registry.has_fake_lsp_server(&LanguageServerName::new_static("fake-server")));
    }
}
