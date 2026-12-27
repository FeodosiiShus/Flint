#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1949 lines")
)]
use anyhow::{Result, bail};
use async_trait::async_trait;
use collections::{HashMap, HashSet};
use gpui::{AsyncApp, SharedString};
use language::{
    InstalledPackage, LanguageName, LspAdapter, LspAdapterDelegate, LspInstaller, ProjectFit,
    ServerProjectFit, Toolchain,
};
use lsp::{CodeActionKind, LanguageServerBinary, LanguageServerName, Uri};
use node_runtime::{NodeRuntime, VersionStrategy};
use project::Fs;
use project::lsp_store::language_server_settings;
use regex::Regex;
use semver::Version;
use serde_json::{Value, json};
use std::{
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};
use sysinfo::{MemoryRefreshKind, RefreshKind, System};
use util::{ResultExt, merge_json_value_into, rel_path::RelPath};

const CODE_LENS_SHOW_LOCATIONS_COMMAND: &str = "editor.action.showReferences";
const TSGO_EXECUTABLE_NAME: &str = if cfg!(windows) { "tsc.exe" } else { "tsc" };
const TSRS_EXECUTABLE_NAME: &str = if cfg!(windows) { "tsrs.exe" } else { "tsrs" };
const GO_MEMORY_LIMIT_VARIABLE: &str = "GOMEMLIMIT";
const MEBIBYTE: u64 = 1024 * 1024;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;
pub(crate) const TSSERVER_LIBRARY: &str = "tsserver.js";
/// Where Yarn Plug'n'Play projects keep the TypeScript editors run, there being no `node_modules`.
const YARN_TYPESCRIPT_SDK: &str = ".yarn/sdks/typescript";
/// How many configurations, counting the ones they extend, a probe reads at most.
const MAX_TSCONFIGS: usize = 256;

/// The native TypeScript language servers: Microsoft's Go port (`tsgo`), and `tsrs`, an
/// experimental Rust port of it that speaks the same protocol, takes the same settings and uses
/// less memory. Only `tsgo` runs by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeServer {
    Tsgo,
    Tsrs,
}

impl NativeServer {
    fn name(self) -> LanguageServerName {
        match self {
            Self::Tsgo => LanguageServerName::new_static("tsgo"),
            Self::Tsrs => LanguageServerName::new_static("tsrs"),
        }
    }

    fn npm_platform_package_name(
        self,
        operating_system: &str,
        architecture: &str,
    ) -> Result<String> {
        let name = self.name();
        let (platform, processor) = match (self, operating_system, architecture) {
            (Self::Tsgo, "macos", "aarch64") => ("darwin", "arm64"),
            (Self::Tsgo, "macos", "x86_64") => ("darwin", "x64"),
            (Self::Tsgo, "linux", "aarch64") => ("linux", "arm64"),
            (Self::Tsgo, "linux", "x86_64") => ("linux", "x64"),
            (Self::Tsgo, "windows", "aarch64") => ("win32", "arm64"),
            (Self::Tsgo, "windows", "x86_64") => ("win32", "x64"),
            (Self::Tsrs, "macos", "aarch64") => ("darwin", "arm64"),
            (Self::Tsrs, "linux", "aarch64") => ("linux", "arm64-gnu"),
            (Self::Tsrs, "linux", "x86_64") => ("linux", "x64-gnu"),
            _ => bail!("{name} has no build for {operating_system} on {architecture}"),
        };
        Ok(match self {
            Self::Tsgo => format!("@typescript/typescript-{platform}-{processor}"),
            Self::Tsrs => format!("@tsrs/{platform}-{processor}"),
        })
    }

    fn current_platform_package_name(self) -> Result<String> {
        self.npm_platform_package_name(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn binary(self, container_dir: &Path, package_name: &str) -> LanguageServerBinary {
        let package_dir = container_dir.join("node_modules").join(package_name);
        LanguageServerBinary {
            path: match self {
                Self::Tsgo => package_dir.join("lib").join(TSGO_EXECUTABLE_NAME),
                Self::Tsrs => package_dir.join(TSRS_EXECUTABLE_NAME),
            },
            arguments: vec!["--lsp".into(), "--stdio".into()],
            env: None,
        }
    }

    fn default_env(self) -> HashMap<String, String> {
        match self {
            Self::Tsgo => default_server_env(),
            // A Rust server frees memory as soon as it drops it.
            Self::Tsrs => HashMap::default(),
        }
    }
}

pub struct TsgoLspAdapter {
    node: NodeRuntime,
    fs: Arc<dyn Fs>,
    server: NativeServer,
}

impl TsgoLspAdapter {
    /// The package whose version a project pins; folders resolving different versions of it
    /// never share a tsgo.
    pub const PROJECT_PACKAGE: &str = "typescript";

    pub fn new(node: NodeRuntime, fs: Arc<dyn Fs>) -> Self {
        TsgoLspAdapter {
            node,
            fs,
            server: NativeServer::Tsgo,
        }
    }

    pub fn tsrs(node: NodeRuntime, fs: Arc<dyn Fs>) -> Self {
        TsgoLspAdapter {
            node,
            fs,
            server: NativeServer::Tsrs,
        }
    }
}

/// The native `tsc` of the TypeScript 7 a project installs, as Node resolves it from the
/// worktree: hoisted next to `typescript` (npm, Yarn, Bun), beside the real `typescript`
/// directory in pnpm's store, or nested inside `typescript` when npm could not hoist it.
async fn find_project_tsgo(
    fs: &dyn Fs,
    worktree_root: &Path,
    platform_package: &str,
) -> Option<PathBuf> {
    let executable = Path::new("lib").join(TSGO_EXECUTABLE_NAME);
    for directory in language::package_resolution_directories(fs, worktree_root).await {
        let node_modules = directory.join("node_modules");
        let typescript = node_modules.join(TsgoLspAdapter::PROJECT_PACKAGE);
        let mut candidates = vec![
            node_modules.join(platform_package).join(&executable),
            typescript
                .join("node_modules")
                .join(platform_package)
                .join(&executable),
        ];
        if let Ok(real_typescript) = fs.canonicalize(&typescript).await
            && let Some(store_node_modules) = real_typescript.parent()
        {
            candidates.push(store_node_modules.join(platform_package).join(&executable));
        }
        for candidate in candidates {
            if fs.is_file(&candidate).await {
                return Some(candidate);
            }
        }
    }
    None
}

/// The TypeScript a folder builds with, as Node resolves `typescript` from it.
pub(crate) async fn find_project_typescript(
    fs: &dyn Fs,
    worktree_root: &Path,
) -> Option<InstalledPackage> {
    for directory in language::package_resolution_directories(fs, worktree_root).await {
        let yarn_sdk = directory.join(YARN_TYPESCRIPT_SDK);
        if fs
            .is_file(&yarn_sdk.join("lib").join(TSSERVER_LIBRARY))
            .await
        {
            let version = fs
                .load(&yarn_sdk.join("package.json"))
                .await
                .ok()
                .and_then(|manifest| serde_json::from_str::<Value>(&manifest).ok())
                .and_then(|manifest| Some(manifest.get("version")?.as_str()?.to_owned()));
            return Some(InstalledPackage {
                name: TsgoLspAdapter::PROJECT_PACKAGE.to_owned(),
                directory: yarn_sdk,
                version,
            });
        }
        if let Some(typescript) =
            language::installed_package_in(fs, &directory, TsgoLspAdapter::PROJECT_PACKAGE).await
        {
            return Some(typescript);
        }
    }
    None
}

/// Which server checks a folder's TypeScript the way the TypeScript it builds with does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProjectTypeScript {
    /// tsgo, as TypeScript 7: the project's own when it installs TypeScript 7, Flint's otherwise.
    Native { installation: Option<SharedString> },
    /// vtsls, running the `tsserver` of the older TypeScript the project installs.
    Tsserver {
        tsdk: PathBuf,
        installation: SharedString,
    },
}

/// TypeScript 6 already has TypeScript 7's defaults, and fails on every option 7 removes unless a
/// configuration sets `ignoreDeprecations: "6.0"`, so tsgo, many times faster and lighter than
/// `tsserver`, checks such a project the same as long as none does. Before 6, the defaults
/// differ (`strict` was off, every `@types` package was included), so only the project's own
/// `tsserver` gets its types right.
pub(crate) async fn project_typescript(
    fs: &dyn Fs,
    worktree_root: &Path,
    tsconfigs: &[PathBuf],
) -> ProjectTypeScript {
    let Some(typescript) = find_project_typescript(fs, worktree_root).await else {
        return ProjectTypeScript::Native { installation: None };
    };
    let tsdk = typescript.directory.join("lib");
    match typescript.major_version() {
        Some(major) if major >= 7 => ProjectTypeScript::Native {
            installation: Some(typescript.installation()),
        },
        Some(6) if !silences_typescript_6_deprecations(fs, tsconfigs).await => {
            ProjectTypeScript::Native { installation: None }
        }
        _ if fs.is_file(&tsdk.join(TSSERVER_LIBRARY)).await => ProjectTypeScript::Tsserver {
            tsdk,
            installation: typescript.installation(),
        },
        // A TypeScript without `tsserver` leaves tsgo as the only server that can check it.
        _ => ProjectTypeScript::Native {
            installation: Some(typescript.installation()),
        },
    }
}

fn is_typescript_configuration(path: &RelPath) -> bool {
    path.file_name().is_some_and(|file_name| {
        (file_name.starts_with("tsconfig") || file_name.starts_with("jsconfig"))
            && file_name.ends_with(".json")
    })
}

/// Whether one of the configurations, or one they extend, sets `ignoreDeprecations: "6.0"`.
async fn silences_typescript_6_deprecations(fs: &dyn Fs, tsconfigs: &[PathBuf]) -> bool {
    let mut pending = tsconfigs.to_vec();
    pending.reverse();
    let mut visited = HashSet::default();
    while let Some(path) = pending.pop() {
        if visited.len() >= MAX_TSCONFIGS {
            break;
        }
        if !visited.insert(path.clone()) {
            continue;
        }
        let Some(configuration) = fs
            .load(&path)
            .await
            .ok()
            .and_then(|text| settings::parse_json_with_comments::<Value>(&text).ok())
        else {
            continue;
        };
        if configuration
            .pointer("/compilerOptions/ignoreDeprecations")
            .and_then(Value::as_str)
            == Some("6.0")
        {
            return true;
        }
        let extended = match configuration.get("extends") {
            Some(Value::String(extended)) => vec![extended.as_str()],
            Some(Value::Array(extended)) => extended.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        for extended in extended {
            if let Some(extended) = resolve_extended_configuration(fs, &path, extended).await {
                pending.push(extended);
            }
        }
    }
    false
}

/// Resolves `extends` as TypeScript does: a path relative to the configuration, or a module in
/// `node_modules`, with `.json` added when the name has none.
async fn resolve_extended_configuration(
    fs: &dyn Fs,
    configuration: &Path,
    extended: &str,
) -> Option<PathBuf> {
    let directory = configuration.parent()?;
    let candidates_at = |base: PathBuf, is_module: bool| {
        let mut candidates = vec![base.clone()];
        if !extended.ends_with(".json") {
            let mut with_extension = base.clone().into_os_string();
            with_extension.push(".json");
            candidates.push(PathBuf::from(with_extension));
        }
        if is_module {
            candidates.push(base.join("tsconfig.json"));
        }
        candidates
    };
    let candidates = if extended.starts_with("./")
        || extended.starts_with("../")
        || Path::new(extended).is_absolute()
    {
        let path = directory.join(extended);
        candidates_at(
            util::paths::normalize_lexically(&path).unwrap_or(path),
            false,
        )
    } else {
        directory
            .ancestors()
            .flat_map(|ancestor| candidates_at(ancestor.join("node_modules").join(extended), true))
            .collect()
    };
    for candidate in candidates {
        if fs.is_file(&candidate).await {
            return Some(candidate);
        }
    }
    None
}

/// Starts tsgo or vtsls in each folder, whichever checks it as the TypeScript it builds with.
pub(crate) struct TypeScriptServerFit {
    serves_tsserver_projects: bool,
}

impl TypeScriptServerFit {
    pub(crate) fn tsgo() -> Self {
        Self {
            serves_tsserver_projects: false,
        }
    }

    pub(crate) fn vtsls() -> Self {
        Self {
            serves_tsserver_projects: true,
        }
    }
}

#[async_trait]
impl ServerProjectFit for TypeScriptServerFit {
    fn reads(&self, path: &RelPath) -> bool {
        is_typescript_configuration(path)
    }

    async fn probe(
        &self,
        worktree_root: &Path,
        worktree_files: &[PathBuf],
        fs: &dyn Fs,
    ) -> ProjectFit {
        match project_typescript(fs, worktree_root, worktree_files).await {
            ProjectTypeScript::Native { installation } => ProjectFit {
                serves: !self.serves_tsserver_projects,
                installation: installation.filter(|_| !self.serves_tsserver_projects),
            },
            ProjectTypeScript::Tsserver { installation, .. } => ProjectFit {
                serves: self.serves_tsserver_projects,
                installation: self.serves_tsserver_projects.then_some(installation),
            },
        }
    }
}

/// Go keeps freed heap resident unless a soft memory limit asks it to return pages to the OS.
fn go_memory_limit(total_memory_bytes: u64) -> String {
    let limit = (total_memory_bytes / 4).clamp(2 * GIBIBYTE, 8 * GIBIBYTE);
    format!("{}MiB", limit / MEBIBYTE)
}

fn default_go_memory_limit() -> String {
    let system = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
    );
    go_memory_limit(system.total_memory())
}

fn default_server_env() -> HashMap<String, String> {
    HashMap::from_iter([(
        GO_MEMORY_LIMIT_VARIABLE.to_string(),
        default_go_memory_limit(),
    )])
}

/// The `typescript` and `javascript` settings tsgo and vtsls share, under the names VS Code's
/// TypeScript extension gives them.
pub(crate) fn editor_features_configuration() -> Value {
    json!({
        "inlayHints": {
            "parameterNames": {
                "enabled": "literals",
                "suppressWhenArgumentMatchesName": false
            },
            "parameterTypes": {
                "enabled": true
            },
            "variableTypes": {
                "enabled": true,
                "suppressWhenTypeMatchesName": false
            },
            "propertyDeclarationTypes": {
                "enabled": true
            },
            "functionLikeReturnTypes": {
                "enabled": true
            },
            "enumMemberValues": {
                "enabled": true
            }
        },
        // Resolving an implementations lens searches every file of the program and again from
        // each hit, so in a large monorepo class methods only get one when they are abstract.
        // A references lens on a function that is not exported searches only its own file,
        // which keeps "N usages" on every function, as in IntelliJ, at little cost.
        "implementationsCodeLens": {
            "enabled": true,
            "showOnAllClassMethods": false,
            "showOnInterfaceMethods": true
        },
        "referencesCodeLens": {
            "enabled": true,
            "showOnAllFunctions": true
        },
    })
}

fn workspace_configuration_with_overrides(override_options: Option<Value>) -> Value {
    let config = editor_features_configuration();

    // tsgo asks for the `js/ts` section too and lets it override `typescript` and `javascript`;
    // its auto-import memory switches (`preferences.autoImportFileExcludePatterns`,
    // `suggest.autoImports`) are usually set there.
    let mut default_workspace_configuration = json!({
        "typescript": config,
        "javascript": config,
        "js/ts": {},
    });

    if let Some(override_options) = override_options {
        merge_json_value_into(override_options, &mut default_workspace_configuration)
    }

    default_workspace_configuration
}

impl LspInstaller for TsgoLspAdapter {
    type BinaryVersion = Version;

    /// A project on TypeScript 7 runs its own `tsc --lsp`, so its types are checked by the
    /// version it builds with; other projects run the copy Flint keeps up to date.
    async fn check_if_user_installed(
        &self,
        delegate: &Arc<dyn LspAdapterDelegate>,
        _: Option<Toolchain>,
        _: &AsyncApp,
    ) -> Option<LanguageServerBinary> {
        if self.server != NativeServer::Tsgo {
            return None;
        }
        let platform_package = self.server.current_platform_package_name().log_err()?;
        let executable = find_project_tsgo(
            self.fs.as_ref(),
            delegate.worktree_root_path(),
            &platform_package,
        )
        .await?;
        Some(LanguageServerBinary {
            path: executable,
            arguments: vec!["--lsp".into(), "--stdio".into()],
            env: None,
        })
    }

    async fn fetch_latest_server_version(
        &self,
        _: &Arc<dyn LspAdapterDelegate>,
        _: bool,
        _: &mut AsyncApp,
    ) -> Result<Self::BinaryVersion> {
        let package_name = self.server.current_platform_package_name()?;
        self.node.npm_package_latest_version(&package_name).await
    }

    fn fetch_server_binary(
        &self,
        latest_version: Self::BinaryVersion,
        container_dir: PathBuf,
        _: &Arc<dyn LspAdapterDelegate>,
    ) -> impl Send + Future<Output = Result<LanguageServerBinary>> + use<> {
        let node = self.node.clone();
        let server = self.server;

        async move {
            let package_name = server.current_platform_package_name()?;
            let version = latest_version.to_string();

            node.npm_install_packages(&container_dir, &[(package_name.as_str(), version.as_str())])
                .await?;

            let binary = server.binary(&container_dir, &package_name);
            anyhow::ensure!(
                binary.path.exists(),
                "{} executable is missing at {:?}",
                server.name(),
                binary.path
            );
            Ok(binary)
        }
    }

    fn check_if_version_installed(
        &self,
        version: &Self::BinaryVersion,
        container_dir: &PathBuf,
        _: &Arc<dyn LspAdapterDelegate>,
    ) -> impl Send + Future<Output = Option<LanguageServerBinary>> + use<> {
        let node = self.node.clone();
        let server = self.server;
        let server_version = version.clone();
        let container_dir = container_dir.clone();

        async move {
            let package_name = server.current_platform_package_name().log_err()?;
            let binary = server.binary(&container_dir, &package_name);

            if node
                .should_install_npm_package(
                    &package_name,
                    &binary.path,
                    &container_dir,
                    VersionStrategy::Latest(&server_version),
                )
                .await
            {
                return None;
            }

            Some(binary)
        }
    }

    async fn cached_server_binary(
        &self,
        container_dir: PathBuf,
        _: &dyn LspAdapterDelegate,
    ) -> Option<LanguageServerBinary> {
        let package_name = self.server.current_platform_package_name().log_err()?;
        let binary = self.server.binary(&container_dir, &package_name);
        binary.path.exists().then_some(binary)
    }
}

#[async_trait(?Send)]
impl LspAdapter for TsgoLspAdapter {
    fn name(&self) -> LanguageServerName {
        self.server.name()
    }

    /// The server learns about installed, upgraded and removed packages only from the changes
    /// inside `node_modules` its watchers ask for, and keeps stale types until it restarts
    /// otherwise.
    fn watches_excluded_directories(&self) -> bool {
        true
    }

    /// tsgo opens the `tsconfig.json` above each file it is given and announces no workspace
    /// folder support, so the window's other folders reach it through their files alone.
    fn finds_projects_from_open_files(&self) -> bool {
        true
    }

    fn default_server_env(&self) -> HashMap<String, String> {
        self.server.default_env()
    }

    fn code_action_kinds(&self) -> Option<Vec<CodeActionKind>> {
        Some(vec![
            CodeActionKind::QUICKFIX,
            CodeActionKind::REFACTOR,
            CodeActionKind::REFACTOR_EXTRACT,
            CodeActionKind::SOURCE,
        ])
    }

    async fn label_for_completion(
        &self,
        item: &lsp::CompletionItem,
        language: &Arc<language::Language>,
    ) -> Option<language::CodeLabel> {
        completion_label(item, language)
    }

    async fn initialization_options(
        self: Arc<Self>,
        _: &Arc<dyn LspAdapterDelegate>,
        _: &mut AsyncApp,
    ) -> Result<Option<Value>> {
        Ok(Some(json!({
            "codeLensShowLocationsCommandName": CODE_LENS_SHOW_LOCATIONS_COMMAND,
        })))
    }

    async fn workspace_configuration(
        self: Arc<Self>,
        delegate: &Arc<dyn LspAdapterDelegate>,
        _: Option<Toolchain>,
        _: Option<Uri>,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let override_options = cx.update(|cx| {
            language_server_settings(delegate.as_ref(), &self.server.name(), cx)
                .and_then(|s| s.settings.clone())
        });

        Ok(workspace_configuration_with_overrides(override_options))
    }

    fn diagnostic_message_to_markdown(&self, message: &str) -> Option<String> {
        enhance_diagnostic_message(message)
    }

    fn language_ids(&self) -> HashMap<LanguageName, String> {
        HashMap::from_iter([
            (LanguageName::new_static("TypeScript"), "typescript".into()),
            (LanguageName::new_static("JavaScript"), "javascript".into()),
            (LanguageName::new_static("TSX"), "typescriptreact".into()),
        ])
    }
}

pub(crate) fn enhance_diagnostic_message(message: &str) -> Option<String> {
    static SINGLE_WORD_REGEX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"'([^\s']*)'").expect("Failed to create REGEX"));

    static MULTI_WORD_REGEX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"'([^']+\s+[^']*)'").expect("Failed to create REGEX"));

    let first = SINGLE_WORD_REGEX.replace_all(message, "`$1`").to_string();
    let second = MULTI_WORD_REGEX
        .replace_all(&first, "\n```typescript\n$1\n```\n")
        .to_string();
    Some(second)
}

pub(crate) fn completion_label(
    item: &lsp::CompletionItem,
    language: &Arc<language::Language>,
) -> Option<language::CodeLabel> {
    use lsp::CompletionItemKind as Kind;
    let label_len = item.label.len();
    let grammar = language.grammar()?;
    let highlight_id = match item.kind? {
        Kind::CLASS | Kind::INTERFACE | Kind::ENUM => grammar.highlight_id_for_name("type"),
        Kind::CONSTRUCTOR => grammar.highlight_id_for_name("type"),
        Kind::CONSTANT => grammar.highlight_id_for_name("constant"),
        Kind::FUNCTION | Kind::METHOD => grammar.highlight_id_for_name("function"),
        Kind::PROPERTY | Kind::FIELD => grammar.highlight_id_for_name("property"),
        Kind::VARIABLE => grammar.highlight_id_for_name("variable"),
        _ => None,
    }?;

    let text = if let Some(description) = item
        .label_details
        .as_ref()
        .and_then(|label_details| label_details.description.as_ref())
    {
        format!("{} {}", item.label, description)
    } else if let Some(detail) = &item.detail {
        format!("{} {}", item.label, detail)
    } else {
        item.label.clone()
    };
    Some(language::CodeLabel::filtered(
        text,
        label_len,
        item.filter_text.as_deref(),
        vec![(0..label_len, highlight_id)],
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        GIBIBYTE, GO_MEMORY_LIMIT_VARIABLE, NativeServer, ProjectTypeScript, TSGO_EXECUTABLE_NAME,
        TypeScriptServerFit, default_server_env, enhance_diagnostic_message, find_project_tsgo,
        find_project_typescript, go_memory_limit, project_typescript,
        workspace_configuration_with_overrides,
    };
    use ::fs::FakeFs;
    use gpui::TestAppContext;
    use language::{ProjectFit, ServerProjectFit as _};
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use util::path;

    #[gpui::test]
    async fn a_project_on_typescript_7_runs_its_own_tsc(cx: &mut TestAppContext) {
        const PLATFORM_PACKAGE: &str = "@typescript/typescript-darwin-arm64";
        let tsc = |package_directory: &str| -> PathBuf {
            Path::new(package_directory)
                .join("lib")
                .join(TSGO_EXECUTABLE_NAME)
        };
        let native_package = json!({ "lib": { (TSGO_EXECUTABLE_NAME): "" } });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/projects"),
            json!({
                "hoisted": {
                    "node_modules": {
                        "typescript": {},
                        "@typescript": { "typescript-darwin-arm64": native_package.clone() },
                    },
                    "packages": { "web": {} },
                },
                "nested": {
                    "node_modules": {
                        "typescript": {
                            "node_modules": {
                                "@typescript": { "typescript-darwin-arm64": native_package.clone() },
                            },
                        },
                    },
                },
                "pnpm": {
                    "node_modules": {
                        ".pnpm": {
                            "typescript@7.0.1": {
                                "node_modules": {
                                    "typescript": {},
                                    "@typescript": { "typescript-darwin-arm64": native_package },
                                },
                            },
                        },
                    },
                },
                "legacy": { "node_modules": { "typescript": {} } },
            }),
        )
        .await;
        fs.insert_symlink(
            path!("/projects/pnpm/node_modules/typescript"),
            PathBuf::from(path!(
                "/projects/pnpm/node_modules/.pnpm/typescript@7.0.1/node_modules/typescript"
            )),
        )
        .await;

        let find = |root: &'static str| {
            let fs = fs.clone();
            async move { find_project_tsgo(fs.as_ref(), Path::new(root), PLATFORM_PACKAGE).await }
        };
        assert_eq!(
            find(path!("/projects/hoisted/packages/web")).await,
            Some(tsc(path!(
                "/projects/hoisted/node_modules/@typescript/typescript-darwin-arm64"
            ))),
            "a package of a monorepo runs the repository's TypeScript"
        );
        assert_eq!(
            find(path!("/projects/nested")).await,
            Some(tsc(path!(
                "/projects/nested/node_modules/typescript/node_modules/@typescript/typescript-darwin-arm64"
            )))
        );
        assert_eq!(
            find(path!("/projects/pnpm")).await,
            Some(tsc(path!(
                "/projects/pnpm/node_modules/.pnpm/typescript@7.0.1/node_modules/@typescript/typescript-darwin-arm64"
            ))),
            "pnpm keeps the native package next to the real typescript directory"
        );
        assert_eq!(
            find(path!("/projects/legacy")).await,
            None,
            "TypeScript before 7 has no native tsc, so Flint's tsgo runs"
        );
    }

    fn typescript(version: &str, has_tsserver: bool) -> serde_json::Value {
        let lib = if has_tsserver {
            json!({ "tsserver.js": "" })
        } else {
            json!({})
        };
        json!({ "package.json": format!(r#"{{ "version": "{version}" }}"#), "lib": lib })
    }

    #[gpui::test]
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    async fn each_project_is_checked_like_the_typescript_it_builds_with(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/projects"),
            json!({
                "plain": { "index.js": "" },
                "seven": { "node_modules": { "typescript": typescript("7.0.1", false) } },
                "six": {
                    "node_modules": { "typescript": typescript("6.0.2", true) },
                    "tsconfig.json": r#"{
                        // "ignoreDeprecations": "6.0",
                        "compilerOptions": { "strict": true, },
                    }"#,
                },
                "six-with-removed-options": {
                    "node_modules": {
                        "typescript": typescript("6.0.2", true),
                        "@company": {
                            "tsconfig": {
                                "base.json": r#"{ "compilerOptions": { "ignoreDeprecations": "6.0", "baseUrl": "." } }"#,
                            },
                        },
                    },
                    "packages": {
                        "web": {
                            "tsconfig.json": r#"{ "extends": "../../tsconfig.shared" }"#,
                        },
                    },
                    "tsconfig.shared.json": r#"{ "extends": ["@company/tsconfig/base"] }"#,
                },
                "monorepo": {
                    "node_modules": { "typescript": typescript("5.9.3", true) },
                    "packages": { "web": { "tsconfig.json": "{}" } },
                },
                "plug-n-play": {
                    ".yarn": {
                        "sdks": {
                            "typescript": {
                                "package.json": r#"{ "version": "5.4.5-sdk" }"#,
                                "lib": { "tsserver.js": "" },
                            },
                        },
                    },
                },
            }),
        )
        .await;

        let check = |root: &'static str, tsconfigs: &'static [&'static str]| {
            let fs = fs.clone();
            async move {
                let tsconfigs = tsconfigs.iter().map(PathBuf::from).collect::<Vec<_>>();
                project_typescript(fs.as_ref(), Path::new(root), &tsconfigs).await
            }
        };
        assert_eq!(
            check(path!("/projects/plain"), &[]).await,
            ProjectTypeScript::Native { installation: None },
            "a project without TypeScript is checked by Flint's tsgo"
        );
        assert_eq!(
            check(path!("/projects/seven"), &[]).await,
            ProjectTypeScript::Native {
                installation: Some(gpui::SharedString::new_static("typescript@7.0.1"))
            },
            "a project on TypeScript 7 runs its own tsgo"
        );
        assert_eq!(
            check(
                path!("/projects/six"),
                &[path!("/projects/six/tsconfig.json")]
            )
            .await,
            ProjectTypeScript::Native { installation: None },
            "TypeScript 6 without removed options checks like 7, so Flint's tsgo stands in"
        );
        assert_eq!(
            check(
                path!("/projects/six-with-removed-options"),
                &[path!(
                    "/projects/six-with-removed-options/packages/web/tsconfig.json"
                )]
            )
            .await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!(
                    "/projects/six-with-removed-options/node_modules/typescript/lib"
                )),
                installation: gpui::SharedString::new_static("typescript@6.0.2"),
            },
            "an extended configuration keeping options TypeScript 7 removed needs TypeScript 6"
        );
        assert_eq!(
            check(
                path!("/projects/monorepo/packages/web"),
                &[path!("/projects/monorepo/packages/web/tsconfig.json")]
            )
            .await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/projects/monorepo/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@5.9.3"),
            },
            "a package of a monorepo uses the repository's TypeScript"
        );
        assert_eq!(
            check(path!("/projects/plug-n-play"), &[]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/projects/plug-n-play/.yarn/sdks/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@5.4.5-sdk"),
            },
            "Yarn Plug'n'Play projects run the TypeScript of their editor SDK"
        );

        let fits = |root: &'static str| {
            let fs = fs.clone();
            async move {
                let root = Path::new(root);
                (
                    TypeScriptServerFit::tsgo()
                        .probe(root, &[], fs.as_ref())
                        .await,
                    TypeScriptServerFit::vtsls()
                        .probe(root, &[], fs.as_ref())
                        .await,
                )
            }
        };
        assert_eq!(
            fits(path!("/projects/seven")).await,
            (
                ProjectFit {
                    serves: true,
                    installation: Some(gpui::SharedString::new_static("typescript@7.0.1"))
                },
                ProjectFit {
                    serves: false,
                    installation: None
                },
            )
        );
        assert_eq!(
            fits(path!("/projects/monorepo")).await,
            (
                ProjectFit {
                    serves: false,
                    installation: None
                },
                ProjectFit {
                    serves: true,
                    installation: Some(gpui::SharedString::new_static("typescript@5.9.3"))
                },
            ),
            "exactly one of the two servers serves a project"
        );
    }

    #[gpui::test]
    async fn linked_worktrees_use_the_repository_typescript_unless_they_install_their_own(
        cx: &mut TestAppContext,
    ) {
        const PLATFORM_PACKAGE: &str = "@typescript/typescript-darwin-arm64";
        let native_package = json!({ "lib": { (TSGO_EXECUTABLE_NAME): "" } });
        let tsc = |package_directory: &str| -> PathBuf {
            Path::new(package_directory)
                .join("lib")
                .join(TSGO_EXECUTABLE_NAME)
        };
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/repo"),
            json!({
                ".git": {
                    "worktrees": {
                        "feature": { "commondir": "../../", "HEAD": "ref: refs/heads/feature" },
                        "local": { "commondir": "../../", "HEAD": "ref: refs/heads/local" },
                    },
                },
                "node_modules": {
                    "typescript": typescript("5.9.3", true),
                    "@typescript": { "typescript-darwin-arm64": native_package.clone() },
                },
                "package.json": "{}",
            }),
        )
        .await;
        fs.insert_tree(
            path!("/repo-seven"),
            json!({
                ".git": {
                    "worktrees": {
                        "seven": { "commondir": "../../", "HEAD": "ref: refs/heads/seven" },
                    },
                },
                "node_modules": {
                    "typescript": typescript("7.0.1", false),
                    "@typescript": { "typescript-darwin-arm64": native_package.clone() },
                },
                "package.json": "{}",
            }),
        )
        .await;
        fs.insert_tree(
            path!("/worktrees/feature"),
            json!({
                ".git": "gitdir: /repo/.git/worktrees/feature",
                "package.json": "{}",
                "packages": { "web": { "src": { "main.ts": "" } } },
            }),
        )
        .await;
        fs.insert_tree(
            path!("/worktrees/local"),
            json!({
                ".git": "gitdir: /repo/.git/worktrees/local",
                "node_modules": {
                    "typescript": typescript("7.1.0", true),
                    "@typescript": { "typescript-darwin-arm64": native_package },
                },
            }),
        )
        .await;
        fs.insert_tree(
            path!("/worktrees/seven"),
            json!({
                ".git": "gitdir: /repo-seven/.git/worktrees/seven",
                "packages": { "web": { "src": { "main.ts": "" } } },
            }),
        )
        .await;

        let feature_root = Path::new(path!("/worktrees/feature"));
        let typescript = find_project_typescript(fs.as_ref(), feature_root)
            .await
            .expect("a linked worktree resolves the repository's TypeScript");
        assert_eq!(
            typescript.directory,
            PathBuf::from(path!("/repo/node_modules/typescript"))
        );
        assert_eq!(typescript.version.as_deref(), Some("5.9.3"));
        assert_eq!(
            project_typescript(fs.as_ref(), feature_root, &[]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/repo/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@5.9.3"),
            }
        );
        assert_eq!(
            find_project_tsgo(fs.as_ref(), feature_root, PLATFORM_PACKAGE).await,
            Some(tsc(path!(
                "/repo/node_modules/@typescript/typescript-darwin-arm64"
            )))
        );

        let web = Path::new(path!("/worktrees/feature/packages/web"));
        let typescript = find_project_typescript(fs.as_ref(), web)
            .await
            .expect("a folder inside a linked worktree resolves the repository's TypeScript");
        assert_eq!(
            typescript.directory,
            PathBuf::from(path!("/repo/node_modules/typescript"))
        );
        assert_eq!(
            project_typescript(fs.as_ref(), web, &[]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/repo/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@5.9.3"),
            }
        );

        let seven_web = Path::new(path!("/worktrees/seven/packages/web"));
        assert_eq!(
            find_project_tsgo(fs.as_ref(), seven_web, PLATFORM_PACKAGE).await,
            Some(tsc(path!(
                "/repo-seven/node_modules/@typescript/typescript-darwin-arm64"
            )))
        );
        assert_eq!(
            project_typescript(fs.as_ref(), seven_web, &[]).await,
            ProjectTypeScript::Native {
                installation: Some(gpui::SharedString::new_static("typescript@7.0.1"))
            }
        );

        let local = Path::new(path!("/worktrees/local"));
        let typescript = find_project_typescript(fs.as_ref(), local)
            .await
            .expect("a worktree-local TypeScript overrides the repository's");
        assert_eq!(
            typescript.directory,
            PathBuf::from(path!("/worktrees/local/node_modules/typescript"))
        );
        assert_eq!(typescript.version.as_deref(), Some("7.1.0"));
        assert_eq!(
            project_typescript(fs.as_ref(), local, &[]).await,
            ProjectTypeScript::Native {
                installation: Some(gpui::SharedString::new_static("typescript@7.1.0"))
            }
        );
        assert_eq!(
            find_project_tsgo(fs.as_ref(), local, PLATFORM_PACKAGE).await,
            Some(tsc(path!(
                "/worktrees/local/node_modules/@typescript/typescript-darwin-arm64"
            )))
        );
    }

    #[test]
    fn go_memory_limit_is_a_quarter_of_ram_clamped_to_two_to_eight_gibibytes() {
        assert_eq!(go_memory_limit(16 * GIBIBYTE), "4096MiB");
        assert_eq!(go_memory_limit(24 * GIBIBYTE), "6144MiB");
        assert_eq!(go_memory_limit(4 * GIBIBYTE), "2048MiB");
        assert_eq!(go_memory_limit(64 * GIBIBYTE), "8192MiB");
        assert_eq!(
            go_memory_limit(0),
            "2048MiB",
            "an unknown RAM size still gets the lower bound"
        );
    }

    #[test]
    fn tsgo_defaults_to_a_go_memory_limit() {
        let env = default_server_env();
        let limit = env
            .get(GO_MEMORY_LIMIT_VARIABLE)
            .expect("tsgo should start with a GOMEMLIMIT");
        let mebibytes = limit
            .strip_suffix("MiB")
            .and_then(|mebibytes| mebibytes.parse::<u64>().ok())
            .expect("GOMEMLIMIT should be a whole number of MiB");
        assert!((2048..=8192).contains(&mebibytes), "{limit}");
    }

    #[test]
    fn workspace_configuration_passes_js_ts_settings_through() {
        let defaults = workspace_configuration_with_overrides(None);
        assert_eq!(defaults["js/ts"], json!({}));
        assert_eq!(
            defaults["typescript"]["referencesCodeLens"]["enabled"],
            true
        );
        assert_eq!(
            defaults["typescript"]["referencesCodeLens"]["showOnAllFunctions"], true,
            "every function shows its usages; a function that is not exported is searched for \
             only in its own file"
        );
        assert_eq!(
            defaults["typescript"]["implementationsCodeLens"]["showOnAllClassMethods"], false,
            "a large monorepo should not resolve implementations for every class method"
        );

        let configuration = workspace_configuration_with_overrides(Some(json!({
            "js/ts": {
                "preferences": {
                    "autoImportFileExcludePatterns": ["**/node_modules/@aws-sdk/**"]
                },
                "suggest": { "autoImports": false }
            }
        })));
        assert_eq!(
            configuration["js/ts"],
            json!({
                "preferences": {
                    "autoImportFileExcludePatterns": ["**/node_modules/@aws-sdk/**"]
                },
                "suggest": { "autoImports": false }
            })
        );
        assert_eq!(
            configuration["javascript"]["inlayHints"]["parameterNames"]["enabled"],
            "literals"
        );
    }

    #[test]
    fn enhance_diagnostic_message_formats_quoted_types() {
        let message = "The expected type comes from the return type of this signature.";
        assert_eq!(
            enhance_diagnostic_message(message).expect("Should be some"),
            message
        );

        let message = "Property 'baz' is missing in type '{ foo: string; bar: string; }' but required in type 'User'.";
        let expected = "Property `baz` is missing in type \n```typescript\n{ foo: string; bar: string; }\n```\n but required in type `User`.";
        assert_eq!(
            enhance_diagnostic_message(message).expect("Should be some"),
            expected
        );

        let message = "Type '() => { foo: string; bar: string; }' is not assignable to type 'GetUserFunction'.\n  Property 'baz' is missing in type '{ foo: string; bar: string; }' but required in type 'User'.";
        let expected = "Type \n```typescript\n() => { foo: string; bar: string; }\n```\n is not assignable to type `GetUserFunction`.\n  Property `baz` is missing in type \n```typescript\n{ foo: string; bar: string; }\n```\n but required in type `User`.";
        assert_eq!(
            enhance_diagnostic_message(message).expect("Should be some"),
            expected
        );
    }

    #[test]
    fn maps_supported_platforms_to_npm_platform_packages() {
        let cases = [
            ("macos", "aarch64", "@typescript/typescript-darwin-arm64"),
            ("macos", "x86_64", "@typescript/typescript-darwin-x64"),
            ("linux", "x86_64", "@typescript/typescript-linux-x64"),
            ("linux", "aarch64", "@typescript/typescript-linux-arm64"),
            ("windows", "x86_64", "@typescript/typescript-win32-x64"),
            ("windows", "aarch64", "@typescript/typescript-win32-arm64"),
        ];

        for (operating_system, architecture, expected) in cases {
            let package_name = NativeServer::Tsgo
                .npm_platform_package_name(operating_system, architecture)
                .expect("supported platform should map to a package");
            assert_eq!(package_name, expected);
        }
    }

    #[test]
    fn rejects_platforms_without_a_native_build() {
        for server in [NativeServer::Tsgo, NativeServer::Tsrs] {
            assert!(
                server
                    .npm_platform_package_name("freebsd", "x86_64")
                    .is_err()
            );
            assert!(
                server
                    .npm_platform_package_name("macos", "riscv64")
                    .is_err()
            );
        }
        assert!(
            NativeServer::Tsrs
                .npm_platform_package_name("macos", "x86_64")
                .is_err(),
            "tsrs publishes no Intel macOS build"
        );
    }

    #[test]
    fn tsrs_runs_the_native_binary_of_its_platform_package_without_a_go_memory_limit() {
        let package_name = NativeServer::Tsrs
            .npm_platform_package_name("macos", "aarch64")
            .expect("tsrs has an Apple silicon build");
        assert_eq!(package_name, "@tsrs/darwin-arm64");
        let binary = NativeServer::Tsrs.binary(Path::new("/servers/tsrs"), &package_name);
        assert_eq!(
            binary.path,
            Path::new("/servers/tsrs/node_modules/@tsrs/darwin-arm64/tsrs")
        );
        assert_eq!(binary.arguments, ["--lsp", "--stdio"]);
        assert!(NativeServer::Tsrs.default_env().is_empty());
        assert_eq!(NativeServer::Tsrs.name().0.as_ref(), "tsrs");
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use ::fs::FakeFs;
    use gpui::TestAppContext;
    use language::ProjectFit;
    use serde_json::json;
    use util::path;
    use util::rel_path::RelPath;

    fn typescript_tree(version: &str, has_tsserver: bool) -> serde_json::Value {
        let lib = if has_tsserver {
            json!({ "tsserver.js": "" })
        } else {
            json!({})
        };
        json!({ "package.json": format!(r#"{{ "version": "{version}" }}"#), "lib": lib })
    }

    #[test]
    fn native_server_names_match_registry_keys() {
        assert_eq!(NativeServer::Tsgo.name().0.as_ref(), "tsgo");
        assert_eq!(NativeServer::Tsrs.name().0.as_ref(), "tsrs");
    }

    #[test]
    fn tsgo_binary_uses_platform_package_lib_directory() {
        let binary = NativeServer::Tsgo.binary(
            Path::new("/servers/tsgo"),
            "@typescript/typescript-darwin-arm64",
        );
        assert_eq!(
            binary.path,
            Path::new("/servers/tsgo/node_modules/@typescript/typescript-darwin-arm64/lib")
                .join(TSGO_EXECUTABLE_NAME)
        );
        assert_eq!(binary.arguments, ["--lsp", "--stdio"]);
        assert!(binary.env.is_none());
    }

    #[test]
    fn tsrs_binary_uses_platform_package_root() {
        let binary = NativeServer::Tsrs.binary(Path::new("/servers/tsrs"), "@tsrs/linux-x64-gnu");
        assert_eq!(
            binary.path,
            Path::new("/servers/tsrs/node_modules/@tsrs/linux-x64-gnu").join(TSRS_EXECUTABLE_NAME)
        );
        assert_eq!(binary.arguments, ["--lsp", "--stdio"]);
        assert!(binary.env.is_none());
    }

    #[test]
    fn tsrs_maps_supported_platforms() {
        assert_eq!(
            NativeServer::Tsrs
                .npm_platform_package_name("macos", "aarch64")
                .unwrap(),
            "@tsrs/darwin-arm64"
        );
        assert_eq!(
            NativeServer::Tsrs
                .npm_platform_package_name("linux", "aarch64")
                .unwrap(),
            "@tsrs/linux-arm64-gnu"
        );
        assert_eq!(
            NativeServer::Tsrs
                .npm_platform_package_name("linux", "x86_64")
                .unwrap(),
            "@tsrs/linux-x64-gnu"
        );
    }

    #[test]
    fn tsrs_rejects_unsupported_platforms() {
        assert!(
            NativeServer::Tsrs
                .npm_platform_package_name("macos", "x86_64")
                .is_err()
        );
        assert!(
            NativeServer::Tsrs
                .npm_platform_package_name("windows", "x86_64")
                .is_err()
        );
        assert!(
            NativeServer::Tsrs
                .npm_platform_package_name("linux", "riscv64")
                .is_err()
        );
    }

    #[test]
    fn tsgo_rejects_unknown_platforms() {
        assert!(
            NativeServer::Tsgo
                .npm_platform_package_name("freebsd", "x86_64")
                .is_err()
        );
        assert!(
            NativeServer::Tsgo
                .npm_platform_package_name("macos", "ppc64")
                .is_err()
        );
        assert!(
            NativeServer::Tsgo
                .npm_platform_package_name("x", "y")
                .is_err()
        );
    }

    #[test]
    fn tsgo_default_environment_only_sets_go_memory_limit() {
        let env = NativeServer::Tsgo.default_env();
        assert_eq!(env.len(), 1);
        assert!(env.contains_key(GO_MEMORY_LIMIT_VARIABLE));
        assert!(env[GO_MEMORY_LIMIT_VARIABLE].ends_with("MiB"));
    }

    #[test]
    fn default_go_memory_limit_is_within_bounds() {
        let value = default_go_memory_limit();
        let numeric: u64 = value
            .strip_suffix("MiB")
            .expect("MiB suffix")
            .parse()
            .expect("numeric MiB");
        assert!((2048..=8192).contains(&numeric), "{value}");
    }

    #[test]
    fn go_memory_limit_clamps_at_upper_bound() {
        assert_eq!(go_memory_limit(32 * GIBIBYTE), "8192MiB");
        assert_eq!(go_memory_limit(33 * GIBIBYTE), "8192MiB");
        assert_eq!(go_memory_limit(u64::MAX), "8192MiB");
    }

    #[test]
    fn go_memory_limit_clamps_at_lower_bound() {
        assert_eq!(go_memory_limit(GIBIBYTE), "2048MiB");
        assert_eq!(go_memory_limit(4 * GIBIBYTE), "2048MiB");
        assert_eq!(go_memory_limit(7 * GIBIBYTE), "2048MiB");
    }

    #[test]
    fn go_memory_limit_tracks_quarter_ram_between_bounds() {
        assert_eq!(go_memory_limit(20 * GIBIBYTE), "5120MiB");
        assert_eq!(go_memory_limit(28 * GIBIBYTE), "7168MiB");
    }

    #[test]
    fn editor_features_configuration_has_expected_defaults() {
        let config = editor_features_configuration();
        assert_eq!(
            config["inlayHints"]["parameterNames"]["enabled"],
            "literals"
        );
        assert_eq!(
            config["inlayHints"]["parameterNames"]["suppressWhenArgumentMatchesName"],
            false
        );
        assert_eq!(config["inlayHints"]["variableTypes"]["enabled"], true);
        assert_eq!(
            config["implementationsCodeLens"]["showOnInterfaceMethods"],
            true
        );
        assert_eq!(config["referencesCodeLens"]["showOnAllFunctions"], true);
    }

    #[test]
    fn workspace_configuration_defaults_share_js_ts_config() {
        let config = workspace_configuration_with_overrides(None);
        assert_eq!(config["typescript"], config["javascript"]);
        assert_eq!(config["js/ts"], json!({}));
    }

    #[test]
    fn workspace_configuration_override_replaces_nested_tsgo_settings() {
        let config = workspace_configuration_with_overrides(Some(json!({
            "typescript": {
                "inlayHints": {
                    "parameterNames": { "enabled": "none" }
                }
            }
        })));
        assert_eq!(
            config["typescript"]["inlayHints"]["parameterNames"]["enabled"],
            "none"
        );
        assert_eq!(
            config["javascript"]["inlayHints"]["parameterNames"]["enabled"],
            "literals"
        );
    }

    #[test]
    fn workspace_configuration_preserves_unrelated_default_sections() {
        let config = workspace_configuration_with_overrides(Some(json!({
            "javascript": {
                "referencesCodeLens": { "enabled": false }
            }
        })));
        assert_eq!(config["javascript"]["referencesCodeLens"]["enabled"], false);
        assert_eq!(
            config["javascript"]["implementationsCodeLens"]["enabled"],
            true
        );
        assert_eq!(config["typescript"]["referencesCodeLens"]["enabled"], true);
    }

    #[test]
    fn enhance_diagnostic_message_leaves_unquoted_text_unchanged() {
        let message = "Type is not assignable";
        assert_eq!(
            enhance_diagnostic_message(message),
            Some(message.to_string())
        );
    }

    #[test]
    fn enhance_diagnostic_message_wraps_single_quoted_word() {
        assert_eq!(
            enhance_diagnostic_message("Cannot find name 'foo'."),
            Some("Cannot find name `foo`.".to_string())
        );
    }

    #[test]
    fn enhance_diagnostic_message_wraps_multi_word_type_in_code_block() {
        assert_eq!(
            enhance_diagnostic_message("Property 'baz' is missing in type '{ a: string }'."),
            Some(
                "Property `baz` is missing in type \n```typescript\n{ a: string }\n```\n."
                    .to_string()
            )
        );
    }

    #[test]
    fn enhance_diagnostic_message_wraps_multiple_single_words() {
        assert_eq!(
            enhance_diagnostic_message("Type 'A' is not assignable to 'B'."),
            Some("Type `A` is not assignable to `B`.".to_string())
        );
    }

    #[test]
    fn enhance_diagnostic_message_preserves_apostrophes_without_pair() {
        let message = "Value doesn't exist";
        assert_eq!(
            enhance_diagnostic_message(message),
            Some(message.to_string())
        );
    }

    #[test]
    fn enhance_diagnostic_message_handles_empty_quoted_word() {
        assert_eq!(
            enhance_diagnostic_message("Found '' in type"),
            Some("Found `` in type".to_string())
        );
    }

    #[test]
    fn enhance_diagnostic_message_handles_newlines_in_quoted_type() {
        let message = "Type '{ a: string;\n b: number }' is wrong";
        assert_eq!(
            enhance_diagnostic_message(message),
            Some("Type \n```typescript\n{ a: string;\n b: number }\n```\n is wrong".to_string())
        );
    }

    #[test]
    fn typescript_configuration_predicate_matches_tsconfig_and_jsconfig_files() {
        for path in [
            "tsconfig.json",
            "tsconfig.base.json",
            "jsconfig.json",
            "packages/web/tsconfig.app.json",
            "apps/app/jsconfig.test.json",
        ] {
            let path = RelPath::from_unix_str(path).unwrap();
            assert!(is_typescript_configuration(path), "{path:?}");
        }
    }

    #[test]
    fn typescript_configuration_predicate_rejects_other_files() {
        for path in [
            "package.json",
            "tsconfig",
            "tsconfig.ts",
            "tsconfig.json.bak",
            ".tsconfig.json",
            "mytsconfig.json",
            "src/tsconfig.tsx",
        ] {
            let path = RelPath::from_unix_str(path).unwrap();
            assert!(!is_typescript_configuration(path), "{path:?}");
        }
    }

    #[test]
    fn typescript_configuration_predicate_rejects_empty_path() {
        assert!(!is_typescript_configuration(RelPath::empty()));
    }

    #[test]
    fn server_fit_reads_only_typescript_configurations() {
        let tsgo = TypeScriptServerFit::tsgo();
        let vtsls = TypeScriptServerFit::vtsls();
        let tsconfig = RelPath::from_unix_str("packages/web/tsconfig.json").unwrap();
        let other = RelPath::from_unix_str("packages/web/index.ts").unwrap();
        assert!(tsgo.reads(tsconfig));
        assert!(vtsls.reads(tsconfig));
        assert!(!tsgo.reads(other));
        assert!(!vtsls.reads(other));
    }

    #[test]
    fn tsgo_and_vtsls_fit_modes_are_distinct() {
        let tsgo = TypeScriptServerFit::tsgo();
        let vtsls = TypeScriptServerFit::vtsls();
        assert!(!tsgo.serves_tsserver_projects);
        assert!(vtsls.serves_tsserver_projects);
    }

    #[gpui::test]
    async fn project_with_typescript_five_prefers_vtsls(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({"node_modules": {"typescript": typescript_tree("5.9.3", true)}}),
        )
        .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/proj/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@5.9.3"),
            }
        );
        assert_eq!(
            TypeScriptServerFit::tsgo()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: false,
                installation: None,
            }
        );
        assert_eq!(
            TypeScriptServerFit::vtsls()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("typescript@5.9.3")),
            }
        );
    }

    #[gpui::test]
    async fn project_with_typescript_six_without_deprecation_options_prefers_tsgo(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({"node_modules": {"typescript": typescript_tree("6.0.2", true)}}),
        )
        .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Native { installation: None }
        );
        assert_eq!(
            TypeScriptServerFit::tsgo()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: true,
                installation: None,
            }
        );
    }

    #[gpui::test]
    async fn typescript_without_tsserver_falls_back_to_native_installation(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({"node_modules": {"typescript": typescript_tree("5.9.3", false)}}),
        )
        .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Native {
                installation: Some(gpui::SharedString::new_static("typescript@5.9.3")),
            }
        );
        assert_eq!(
            TypeScriptServerFit::tsgo()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("typescript@5.9.3")),
            }
        );
    }

    #[gpui::test]
    async fn typescript_six_with_relative_extends_silencing_deprecations_uses_tsserver(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {"typescript": typescript_tree("6.0.2", true)},
                "base.json": r#"{ "compilerOptions": { "ignoreDeprecations": "6.0" } }"#,
                "tsconfig.json": r#"{ "extends": "./base" }"#,
            }),
        )
        .await;
        let root = Path::new(path!("/proj"));
        let tsconfig = PathBuf::from(path!("/proj/tsconfig.json"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[tsconfig]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/proj/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@6.0.2"),
            }
        );
    }

    #[gpui::test]
    async fn typescript_six_with_extending_tsconfig_array_uses_tsserver(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {"typescript": typescript_tree("6.0.2", true)},
                "tsconfig.base.json": r#"{ "compilerOptions": { "ignoreDeprecations": "6.0" } }"#,
                "tsconfig.json": r#"{ "extends": ["./tsconfig.base"] }"#,
            }),
        )
        .await;
        let root = Path::new(path!("/proj"));
        let tsconfig = PathBuf::from(path!("/proj/tsconfig.json"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[tsconfig]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/proj/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@6.0.2"),
            }
        );
    }

    #[gpui::test]
    async fn typescript_six_with_cyclic_extends_terminates(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {"typescript": typescript_tree("6.0.2", true)},
                "a.json": r#"{ "extends": "./b.json" }"#,
                "b.json": r#"{ "extends": "./a.json" }"#,
            }),
        )
        .await;
        let root = Path::new(path!("/proj"));
        let tsconfig = PathBuf::from(path!("/proj/a.json"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[tsconfig]).await,
            ProjectTypeScript::Native { installation: None }
        );
    }

    #[gpui::test]
    async fn project_without_typescript_uses_flints_tsgo(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/proj"), json!({"index.ts": ""}))
            .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Native { installation: None }
        );
        assert_eq!(
            TypeScriptServerFit::tsgo()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: true,
                installation: None,
            }
        );
        assert_eq!(
            TypeScriptServerFit::vtsls()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: false,
                installation: None,
            }
        );
    }

    #[gpui::test]
    async fn yarn_sdk_typescript_wins_over_node_modules(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {"typescript": typescript_tree("5.3.3", true)},
                ".yarn": {
                    "sdks": {
                        "typescript": {
                            "package.json": r#"{ "version": "5.4.5-sdk" }"#,
                            "lib": { "tsserver.js": "" }
                        }
                    }
                }
            }),
        )
        .await;
        let package = find_project_typescript(fs.as_ref(), Path::new(path!("/proj")))
            .await
            .expect("yarn sdk");
        assert_eq!(package.name, "typescript");
        assert_eq!(package.version.as_deref(), Some("5.4.5-sdk"));
        assert_eq!(
            package.directory,
            PathBuf::from(path!("/proj/.yarn/sdks/typescript"))
        );
    }

    #[gpui::test]
    async fn yarn_sdk_with_missing_version_still_returns_installation(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                ".yarn": {
                    "sdks": {
                        "typescript": {
                            "package.json": "{",
                            "lib": { "tsserver.js": "" }
                        }
                    }
                }
            }),
        )
        .await;
        let package = find_project_typescript(fs.as_ref(), Path::new(path!("/proj")))
            .await
            .expect("yarn sdk");
        assert_eq!(package.version, None);
        assert_eq!(
            package.installation(),
            gpui::SharedString::from(path!("/proj/.yarn/sdks/typescript"))
        );
    }

    #[gpui::test]
    async fn typescript_with_unparseable_version_uses_tsserver_when_available(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {
                    "typescript": {
                        "package.json": r#"{ "version": "not-semver" }"#,
                        "lib": { "tsserver.js": "" }
                    }
                }
            }),
        )
        .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Tsserver {
                tsdk: PathBuf::from(path!("/proj/node_modules/typescript/lib")),
                installation: gpui::SharedString::new_static("typescript@not-semver"),
            }
        );
    }

    #[gpui::test]
    async fn typescript_seven_without_tsserver_is_native_with_installation(
        cx: &mut TestAppContext,
    ) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({"node_modules": {"typescript": typescript_tree("7.0.1", false)}}),
        )
        .await;
        let root = Path::new(path!("/proj"));
        assert_eq!(
            project_typescript(fs.as_ref(), root, &[]).await,
            ProjectTypeScript::Native {
                installation: Some(gpui::SharedString::new_static("typescript@7.0.1")),
            }
        );
        assert_eq!(
            TypeScriptServerFit::vtsls()
                .probe(root, &[], fs.as_ref())
                .await,
            ProjectFit {
                serves: false,
                installation: None,
            }
        );
    }

    #[gpui::test]
    async fn find_project_tsgo_requires_installed_native_package(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({"node_modules": {"typescript": typescript_tree("7.0.1", true)}}),
        )
        .await;
        assert_eq!(
            find_project_tsgo(
                fs.as_ref(),
                Path::new(path!("/proj")),
                "@typescript/typescript-darwin-arm64"
            )
            .await,
            None
        );
    }

    #[gpui::test]
    async fn resolve_extended_configuration_peeks_into_node_modules(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/proj"),
            json!({
                "node_modules": {
                    "shared-config": {
                        "tsconfig.json": "{}"
                    }
                }
            }),
        )
        .await;
        let config = PathBuf::from(path!("/proj/tsconfig.json"));
        assert_eq!(
            resolve_extended_configuration(fs.as_ref(), &config, "shared-config").await,
            Some(PathBuf::from(path!(
                "/proj/node_modules/shared-config/tsconfig.json"
            )))
        );
    }

    #[gpui::test]
    async fn resolve_extended_configuration_supports_absolute_paths(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/shared"), json!({"tsconfig.base.json": "{}"}))
            .await;
        let config = PathBuf::from(path!("/proj/tsconfig.json"));
        assert_eq!(
            resolve_extended_configuration(fs.as_ref(), &config, path!("/shared/tsconfig.base"))
                .await,
            Some(PathBuf::from(path!("/shared/tsconfig.base.json")))
        );
    }

    #[gpui::test]
    async fn resolve_extended_configuration_returns_none_when_missing(cx: &mut TestAppContext) {
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(path!("/proj"), json!({})).await;
        let config = PathBuf::from(path!("/proj/tsconfig.json"));
        assert_eq!(
            resolve_extended_configuration(fs.as_ref(), &config, "./missing").await,
            None
        );
    }
}
