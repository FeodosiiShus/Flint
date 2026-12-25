use anyhow::{Context as _, Result};
use async_trait::async_trait;
use collections::HashSet;
use gpui::AsyncApp;
use http_client::{
    github::{AssetKind, GitHubLspBinaryVersion, build_asset_url},
    github_download::download_server_binary,
};
use language::{
    LspAdapter, LspAdapterDelegate, LspInstaller, Toolchain, find_installed_package,
    package_resolution_directories,
};
use lsp::{CodeActionKind, LanguageServerBinary, LanguageServerName, Uri};
use node_runtime::NodeRuntime;
use project::Fs;
use project::lsp_store::language_server_settings_for;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use settings::SettingsLocation;
use smol::{fs, stream::StreamExt};
use std::{
    ffi::OsString,
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use util::merge_json_value_into;
use util::{fs::remove_matching, rel_path::RelPath};

const DEFAULT_NODE_ARGUMENTS: &[&str] = &["--max-old-space-size=8192"];
const DIAGNOSTICS_PULL_DELAY: Duration = Duration::from_millis(300);
const CLIENT_FILE_WATCHER_GLOBS: &[&str] = &[
    "**/.eslintr{c.js,c.cjs,c.yaml,c.yml,c,c.json}",
    "**/eslint.config.{js,mjs,cjs,ts,mts,cts}",
    "**/.eslintignore",
    "**/package.json",
];

fn eslint_server_binary_arguments(server_path: &Path) -> Vec<OsString> {
    DEFAULT_NODE_ARGUMENTS
        .iter()
        .map(OsString::from)
        .chain([server_path.into(), "--stdio".into()])
        .collect()
}

/// `execArgv` (VS Code's `eslint.execArgv`) replaces the Node arguments in front of the server script.
fn apply_exec_argv(arguments: &mut Vec<OsString>, settings: Option<&Value>) {
    let Some(exec_argv) = settings
        .and_then(|settings| settings.get("execArgv"))
        .and_then(Value::as_array)
    else {
        return;
    };
    let Some(server_index) = arguments
        .iter()
        .position(|argument| Path::new(argument).ends_with(EsLintLspAdapter::SERVER_PATH))
    else {
        return;
    };
    let node_arguments = exec_argv
        .iter()
        .filter_map(Value::as_str)
        .map(OsString::from)
        .collect::<Vec<_>>();
    arguments.splice(..server_index, node_arguments);
}

fn runs_on_save(settings: Option<&Value>) -> bool {
    settings
        .and_then(|settings| settings.get("run"))
        .and_then(Value::as_str)
        == Some("onSave")
}

pub struct EsLintLspAdapter {
    node: NodeRuntime,
    fs: Arc<dyn Fs>,
}

impl EsLintLspAdapter {
    const CURRENT_VERSION: &'static str = "3.0.24";
    const CURRENT_VERSION_TAG_NAME: &'static str = "release/3.0.24";

    #[cfg(not(windows))]
    const GITHUB_ASSET_KIND: AssetKind = AssetKind::TarGz;
    #[cfg(windows)]
    const GITHUB_ASSET_KIND: AssetKind = AssetKind::Zip;

    const SERVER_PATH: &'static str = "vscode-eslint/server/out/eslintServer.js";
    const SERVER_NAME: LanguageServerName = LanguageServerName::new_static("eslint");

    const FLAT_CONFIG_FILE_NAMES_V8_21: &'static [&'static str] = &["eslint.config.js"];
    const FLAT_CONFIG_FILE_NAMES_V8_57: &'static [&'static str] =
        &["eslint.config.js", "eslint.config.mjs", "eslint.config.cjs"];
    const FLAT_CONFIG_FILE_NAMES_V10: &'static [&'static str] = &[
        "eslint.config.js",
        "eslint.config.mjs",
        "eslint.config.cjs",
        "eslint.config.ts",
        "eslint.config.cts",
        "eslint.config.mts",
    ];
    const LEGACY_CONFIG_FILE_NAMES: &'static [&'static str] = &[
        ".eslintrc",
        ".eslintrc.js",
        ".eslintrc.cjs",
        ".eslintrc.yaml",
        ".eslintrc.yml",
        ".eslintrc.json",
    ];

    pub fn new(node: NodeRuntime, fs: Arc<dyn Fs>) -> Self {
        EsLintLspAdapter { node, fs }
    }

    fn build_destination_path(container_dir: &Path) -> PathBuf {
        container_dir.join(format!("vscode-eslint-{}", Self::CURRENT_VERSION))
    }
}

impl LspInstaller for EsLintLspAdapter {
    type BinaryVersion = GitHubLspBinaryVersion;

    async fn fetch_latest_server_version(
        &self,
        _delegate: &Arc<dyn LspAdapterDelegate>,
        _: bool,
        _: &mut AsyncApp,
    ) -> Result<GitHubLspBinaryVersion> {
        let url = build_asset_url(
            "microsoft/vscode-eslint",
            Self::CURRENT_VERSION_TAG_NAME,
            Self::GITHUB_ASSET_KIND,
        )?;

        Ok(GitHubLspBinaryVersion {
            name: Self::CURRENT_VERSION.into(),
            digest: None,
            url,
        })
    }

    fn fetch_server_binary(
        &self,
        version: GitHubLspBinaryVersion,
        container_dir: PathBuf,
        delegate: &Arc<dyn LspAdapterDelegate>,
    ) -> impl Send + Future<Output = Result<LanguageServerBinary>> + use<> {
        let delegate = delegate.clone();
        let node = self.node.clone();

        async move {
            let destination_path = Self::build_destination_path(&container_dir);
            let server_path = destination_path.join(Self::SERVER_PATH);

            if fs::metadata(&server_path).await.is_err() {
                remove_matching(&container_dir, |_| true).await;

                download_server_binary(
                    &*delegate.http_client(),
                    &version.url,
                    None,
                    &destination_path,
                    Self::GITHUB_ASSET_KIND,
                )
                .await?;

                let mut dir = fs::read_dir(&destination_path).await?;
                let first = dir.next().await.context("missing first file")??;
                let repo_root = destination_path.join("vscode-eslint");
                fs::rename(first.path(), &repo_root).await?;

                #[cfg(target_os = "windows")]
                {
                    handle_symlink(
                        repo_root.join("$shared"),
                        repo_root.join("client").join("src").join("shared"),
                    )
                    .await?;
                    handle_symlink(
                        repo_root.join("$shared"),
                        repo_root.join("server").join("src").join("shared"),
                    )
                    .await?;
                }

                node.run_npm_subcommand(Some(&repo_root), "install", &[])
                    .await?;

                node.run_npm_subcommand(Some(&repo_root), "run-script", &["compile"])
                    .await?;
            }

            Ok(LanguageServerBinary {
                path: node.binary_path().await?,
                env: None,
                arguments: eslint_server_binary_arguments(&server_path),
            })
        }
    }

    async fn cached_server_binary(
        &self,
        container_dir: PathBuf,
        _: &dyn LspAdapterDelegate,
    ) -> Option<LanguageServerBinary> {
        let server_path =
            Self::build_destination_path(&container_dir).join(EsLintLspAdapter::SERVER_PATH);
        fs::metadata(&server_path).await.ok()?;
        Some(LanguageServerBinary {
            path: self.node.binary_path().await.ok()?,
            env: None,
            arguments: eslint_server_binary_arguments(&server_path),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EslintConfigKind {
    Flat,
    Legacy,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct EslintSettingsOverrides {
    use_flat_config: Option<bool>,
    experimental_use_flat_config: Option<bool>,
}

impl EslintSettingsOverrides {
    fn apply_to(self, workspace_configuration: &mut Value) {
        if let Some(use_flat_config) = self.use_flat_config
            && let Some(workspace_configuration) = workspace_configuration.as_object_mut()
        {
            workspace_configuration.insert("useFlatConfig".to_string(), json!(use_flat_config));
        }

        if let Some(experimental_use_flat_config) = self.experimental_use_flat_config
            && let Some(workspace_configuration) = workspace_configuration.as_object_mut()
        {
            let experimental = workspace_configuration
                .entry("experimental")
                .or_insert_with(|| json!({}));
            if let Some(experimental) = experimental.as_object_mut() {
                experimental.insert(
                    "useFlatConfig".to_string(),
                    json!(experimental_use_flat_config),
                );
            }
        }
    }
}

#[async_trait(?Send)]
impl LspAdapter for EsLintLspAdapter {
    /// The ESLint server reads each file's working directory and workspace folder from
    /// `workspace/configuration`, which answers for the folder holding the file.
    fn finds_projects_from_open_files(&self) -> bool {
        true
    }

    fn code_action_kinds(&self) -> Option<Vec<CodeActionKind>> {
        Some(vec![
            CodeActionKind::QUICKFIX,
            CodeActionKind::new("source.fixAll.eslint"),
        ])
    }

    async fn workspace_configuration(
        self: Arc<Self>,
        delegate: &Arc<dyn LspAdapterDelegate>,
        _: Option<Toolchain>,
        requested_uri: Option<Uri>,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let worktree_root = delegate.worktree_root_path();
        let requested_file_path = requested_uri
            .as_ref()
            .filter(|uri| uri.scheme() == "file")
            .and_then(|uri| uri.to_file_path().ok())
            .filter(|path| path.starts_with(worktree_root));
        let eslint_version = find_eslint_version(
            self.fs.as_ref(),
            delegate.as_ref(),
            worktree_root,
            requested_file_path.as_deref(),
        )
        .await?;
        let config_kind = find_eslint_config_kind(
            worktree_root,
            requested_file_path.as_deref(),
            eslint_version.as_ref(),
            self.fs.as_ref(),
        )
        .await;
        let eslint_settings_overrides =
            eslint_settings_overrides_for(eslint_version.as_ref(), config_kind);
        let eslint_node_path = eslint_node_path(self.fs.as_ref(), worktree_root).await;

        let mut default_workspace_configuration = json!({
            "validate": "on",
            "rulesCustomizations": [],
            "run": "onType",
            "nodePath": eslint_node_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            "workingDirectory": {
                "mode": "auto"
            },
            "workspaceFolder": {
                "uri": Uri::from_file_path(worktree_root)
                    .map(|uri| uri.as_str().to_owned())
                    .unwrap_or_default(),
                "name": worktree_root.file_name()
                    .unwrap_or(worktree_root.as_os_str())
                    .to_string_lossy(),
            },
            "problems": {},
            "codeActionOnSave": {
                // We enable this, but without also configuring code_actions_on_format
                // in the Zed configuration, it doesn't have an effect.
                "enable": true,
            },
            "codeAction": {
                "disableRuleComment": {
                    "enable": true,
                    "location": "separateLine",
                },
                "showDocumentation": {
                    "enable": true
                }
            }
        });
        eslint_settings_overrides.apply_to(&mut default_workspace_configuration);

        let file_path = requested_file_path
            .as_ref()
            .and_then(|abs_path| abs_path.strip_prefix(worktree_root).ok())
            .and_then(|p| RelPath::from_unix_str(&p).ok().map(ToOwned::to_owned))
            .unwrap_or_else(|| RelPath::empty().to_owned());
        let override_options = cx.update(|cx| {
            language_server_settings_for(
                SettingsLocation {
                    worktree_id: delegate.worktree_id(),
                    path: &file_path,
                },
                &Self::SERVER_NAME,
                cx,
            )
            .and_then(|s| s.settings.clone())
        });

        if let Some(override_options) = override_options {
            let working_directories = override_options.get("workingDirectories").and_then(|wd| {
                serde_json::from_value::<WorkingDirectories>(wd.clone())
                    .ok()
                    .and_then(|wd| wd.0)
            });

            merge_json_value_into(override_options, &mut default_workspace_configuration);

            let working_directory = working_directories
                .zip(requested_uri)
                .and_then(|(wd, uri)| {
                    determine_working_directory(uri, wd, worktree_root.to_owned())
                });

            if let Some(working_directory) = working_directory
                && let Some(wd) = default_workspace_configuration.get_mut("workingDirectory")
            {
                *wd = serde_json::to_value(working_directory)?;
            }
        }

        Ok(json!({
            "": default_workspace_configuration
        }))
    }

    fn name(&self) -> LanguageServerName {
        Self::SERVER_NAME
    }

    fn apply_settings_to_server_binary(
        &self,
        binary: &mut LanguageServerBinary,
        settings: Option<&Value>,
    ) {
        apply_exec_argv(&mut binary.arguments, settings);
    }

    fn pulls_diagnostics_only_on_save(&self, settings: Option<&Value>) -> bool {
        runs_on_save(settings)
    }

    /// Every pull lints the whole file again, type-aware rules included, so ESLint waits for a
    /// pause in typing like IntelliJ's reanalysis delay instead of linting between keystrokes.
    fn diagnostics_pull_delay(&self) -> Option<Duration> {
        Some(DIAGNOSTICS_PULL_DELAY)
    }

    /// The server reloads its configuration only when its client reports these files changing;
    /// they are VS Code's ESLint client watchers.
    fn client_file_watchers(&self) -> Vec<lsp::FileSystemWatcher> {
        CLIENT_FILE_WATCHER_GLOBS
            .iter()
            .map(|glob| lsp::FileSystemWatcher {
                glob_pattern: lsp::GlobPattern::String((*glob).to_string()),
                kind: None,
            })
            .collect()
    }
}

fn ancestor_directories<'a>(
    worktree_root: &'a Path,
    requested_file: Option<&'a Path>,
) -> impl Iterator<Item = &'a Path> + 'a {
    let start = requested_file
        .filter(|file| file.starts_with(worktree_root))
        .and_then(Path::parent)
        .unwrap_or(worktree_root);

    start
        .ancestors()
        .take_while(move |dir| dir.starts_with(worktree_root))
}

fn flat_config_file_names(version: Option<&Version>) -> &'static [&'static str] {
    match version {
        Some(version) if version.major >= 10 => EsLintLspAdapter::FLAT_CONFIG_FILE_NAMES_V10,
        Some(version) if version.major == 9 => EsLintLspAdapter::FLAT_CONFIG_FILE_NAMES_V8_57,
        Some(version) if version.major == 8 && version.minor >= 57 => {
            EsLintLspAdapter::FLAT_CONFIG_FILE_NAMES_V8_57
        }
        Some(version) if version.major == 8 && version.minor >= 21 => {
            EsLintLspAdapter::FLAT_CONFIG_FILE_NAMES_V8_21
        }
        _ => &[],
    }
}

async fn eslint_search_directories(
    fs: &dyn Fs,
    worktree_root: &Path,
    requested_file: Option<&Path>,
) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let mut visited_directories = HashSet::default();
    for directory in ancestor_directories(worktree_root, requested_file) {
        if visited_directories.insert(directory.to_path_buf()) {
            directories.push(directory.to_path_buf());
        }
    }
    for directory in package_resolution_directories(fs, worktree_root).await {
        if visited_directories.insert(directory.clone()) {
            directories.push(directory);
        }
    }
    directories
}

async fn find_eslint_config_kind(
    worktree_root: &Path,
    requested_file: Option<&Path>,
    version: Option<&Version>,
    fs: &dyn Fs,
) -> Option<EslintConfigKind> {
    let flat_config_file_names = flat_config_file_names(version);
    let directories = eslint_search_directories(fs, worktree_root, requested_file).await;

    for directory in &directories {
        for file_name in flat_config_file_names {
            if fs.is_file(&directory.join(file_name)).await {
                return Some(EslintConfigKind::Flat);
            }
        }

        for file_name in EsLintLspAdapter::LEGACY_CONFIG_FILE_NAMES {
            if fs.is_file(&directory.join(file_name)).await {
                return Some(EslintConfigKind::Legacy);
            }
        }
    }

    None
}

fn eslint_settings_overrides_for(
    version: Option<&Version>,
    config_kind: Option<EslintConfigKind>,
) -> EslintSettingsOverrides {
    // vscode-eslint 3.x already discovers config files and chooses a working
    // directory from the active file on its own. Zed only overrides settings
    // for the two cases where leaving everything unset is known to be wrong:
    //
    // - ESLint 8.21-8.56 flat config still needs experimental.useFlatConfig.
    // - ESLint 9.x legacy config needs useFlatConfig = false.
    //
    // All other cases should defer to the server's own defaults and discovery.
    let Some(version) = version else {
        return EslintSettingsOverrides::default();
    };

    match config_kind {
        Some(EslintConfigKind::Flat) if version.major == 8 && (21..57).contains(&version.minor) => {
            EslintSettingsOverrides {
                use_flat_config: None,
                experimental_use_flat_config: Some(true),
            }
        }
        Some(EslintConfigKind::Legacy) if version.major == 9 => EslintSettingsOverrides {
            use_flat_config: Some(false),
            experimental_use_flat_config: None,
        },
        _ => EslintSettingsOverrides::default(),
    }
}

async fn read_installed_eslint_version(fs: &dyn Fs, directory: &Path) -> Result<Option<Version>> {
    let package_json_path = directory
        .join("node_modules")
        .join("eslint")
        .join("package.json");
    let Some(metadata) = fs.metadata(&package_json_path).await? else {
        return Ok(None);
    };
    if metadata.is_dir {
        return Ok(None);
    }
    let contents = fs
        .load(&package_json_path)
        .await
        .with_context(|| format!("reading {package_json_path:?}"))?;
    #[derive(Deserialize)]
    struct PackageJson {
        version: Version,
    }
    let package_json: PackageJson = serde_json::from_str(&contents)
        .with_context(|| format!("parsing {package_json_path:?}"))?;
    Ok(Some(package_json.version))
}

async fn find_installed_eslint_version(
    fs: &dyn Fs,
    worktree_root: &Path,
    requested_file: Option<&Path>,
) -> Result<Option<Version>> {
    for directory in eslint_search_directories(fs, worktree_root, requested_file).await {
        if let Some(version) = read_installed_eslint_version(fs, &directory).await? {
            return Ok(Some(version));
        }
    }
    Ok(None)
}

async fn find_eslint_version(
    fs: &dyn Fs,
    delegate: &dyn LspAdapterDelegate,
    worktree_root: &Path,
    requested_file: Option<&Path>,
) -> Result<Option<Version>> {
    if let Some(version) = find_installed_eslint_version(fs, worktree_root, requested_file).await? {
        return Ok(Some(version));
    }

    Ok(delegate
        .npm_package_installed_version("eslint")
        .await?
        .map(|(_, version)| version))
}

async fn eslint_node_path(fs: &dyn Fs, worktree_root: &Path) -> Option<PathBuf> {
    let package = find_installed_package(fs, worktree_root, "eslint").await?;
    if package.directory.starts_with(worktree_root) {
        return None;
    }
    package.directory.parent().map(Path::to_path_buf)
}

/// On Windows, converts Unix-style separators (/) to Windows-style (\).
/// On Unix, returns the path unchanged
fn normalize_path_separators(path: &str) -> String {
    #[cfg(windows)]
    {
        path.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        path.to_string()
    }
}

fn determine_working_directory(
    uri: Uri,
    working_directories: Vec<WorkingDirectory>,
    workspace_folder_path: PathBuf,
) -> Option<ResultWorkingDirectory> {
    let mut working_directory = None;

    for item in working_directories {
        let mut directory: Option<String> = None;
        let mut pattern: Option<String> = None;
        let mut no_cwd = false;
        match item {
            WorkingDirectory::String(contents) => {
                directory = Some(normalize_path_separators(&contents));
            }
            WorkingDirectory::LegacyDirectoryItem(legacy_directory_item) => {
                directory = Some(normalize_path_separators(&legacy_directory_item.directory));
                no_cwd = !legacy_directory_item.change_process_cwd;
            }
            WorkingDirectory::DirectoryItem(directory_item) => {
                directory = Some(normalize_path_separators(&directory_item.directory));
                if let Some(not_cwd) = directory_item.not_cwd {
                    no_cwd = not_cwd;
                }
            }
            WorkingDirectory::PatternItem(pattern_item) => {
                pattern = Some(normalize_path_separators(&pattern_item.pattern));
                if let Some(not_cwd) = pattern_item.not_cwd {
                    no_cwd = not_cwd;
                }
            }
            WorkingDirectory::ModeItem(mode_item) => {
                working_directory = Some(ResultWorkingDirectory::ModeItem(mode_item));
                continue;
            }
        }

        let mut item_value: Option<String> = None;
        if directory.is_some() || pattern.is_some() {
            let file_path: Option<PathBuf> = (uri.scheme() == "file")
                .then(|| uri.to_file_path().ok())
                .flatten();
            if let Some(file_path) = file_path {
                if let Some(mut directory) = directory {
                    if Path::new(&directory).is_relative() {
                        directory = workspace_folder_path
                            .join(directory)
                            .to_string_lossy()
                            .to_string();
                    }
                    if !directory.ends_with(std::path::MAIN_SEPARATOR) {
                        directory.push(std::path::MAIN_SEPARATOR);
                    }
                    if file_path.starts_with(&directory) {
                        item_value = Some(directory);
                    }
                } else if let Some(mut pattern) = pattern
                    && !pattern.is_empty()
                {
                    if Path::new(&pattern).is_relative() {
                        pattern = workspace_folder_path
                            .join(pattern)
                            .to_string_lossy()
                            .to_string();
                    }
                    if !pattern.ends_with(std::path::MAIN_SEPARATOR) {
                        pattern.push(std::path::MAIN_SEPARATOR);
                    }
                    if let Some(matched) = match_glob_pattern(&pattern, &file_path) {
                        item_value = Some(matched);
                    }
                }
            }
        }
        if let Some(item_value) = item_value {
            if working_directory
                .as_ref()
                .is_none_or(|wd| matches!(wd, ResultWorkingDirectory::ModeItem(_)))
            {
                working_directory = Some(ResultWorkingDirectory::DirectoryItem(DirectoryItem {
                    directory: item_value,
                    not_cwd: Some(no_cwd),
                }));
            } else if let Some(ResultWorkingDirectory::DirectoryItem(item)) = &mut working_directory
                && item.directory.len() < item_value.len()
            {
                item.directory = item_value;
                item.not_cwd = Some(no_cwd);
            }
        }
    }

    working_directory
}

fn match_glob_pattern(pattern: &str, file_path: &Path) -> Option<String> {
    use globset::GlobBuilder;

    let glob = GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .ok()?
        .compile_matcher();

    let mut current = file_path.to_path_buf();
    let mut matched: Option<String> = None;

    while let Some(parent) = current.parent() {
        let mut prefix = parent.to_string_lossy().to_string();
        if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
            prefix.push(std::path::MAIN_SEPARATOR);
        }
        if glob.is_match(&prefix) {
            matched = Some(prefix);
        }
        current = parent.to_path_buf();
    }

    matched
}

#[cfg(target_os = "windows")]
async fn handle_symlink(src_dir: PathBuf, dest_dir: PathBuf) -> Result<()> {
    anyhow::ensure!(
        fs::metadata(&src_dir).await.is_ok(),
        "Directory {src_dir:?} is not present"
    );
    if fs::metadata(&dest_dir).await.is_ok() {
        fs::remove_file(&dest_dir).await?;
    }
    fs::create_dir_all(&dest_dir).await?;
    let mut entries = fs::read_dir(&src_dir).await?;
    while let Some(entry) = entries.try_next().await? {
        let entry_path = entry.path();
        let entry_name = entry.file_name();
        let dest_path = dest_dir.join(&entry_name);
        fs::copy(&entry_path, &dest_path).await?;
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Debug)]
struct LegacyDirectoryItem {
    directory: String,
    #[serde(rename = "changeProcessCWD")]
    change_process_cwd: bool,
}

#[derive(Serialize, Deserialize, Debug)]
struct DirectoryItem {
    directory: String,
    #[serde(rename = "!cwd")]
    not_cwd: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug)]
struct PatternItem {
    pattern: String,
    #[serde(rename = "!cwd")]
    not_cwd: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug)]
struct ModeItem {
    mode: ModeEnum,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum ModeEnum {
    Auto,
    Location,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
enum WorkingDirectory {
    String(String),
    LegacyDirectoryItem(LegacyDirectoryItem),
    DirectoryItem(DirectoryItem),
    PatternItem(PatternItem),
    ModeItem(ModeItem),
}
#[derive(Serialize, Deserialize)]
struct WorkingDirectories(Option<Vec<WorkingDirectory>>);

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
enum ResultWorkingDirectory {
    ModeItem(ModeItem),
    DirectoryItem(DirectoryItem),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_argv_replaces_the_default_node_arguments() {
        let server_path =
            Path::new("/servers/eslint/vscode-eslint-3.0.24").join(EsLintLspAdapter::SERVER_PATH);
        let mut arguments = eslint_server_binary_arguments(&server_path);
        apply_exec_argv(&mut arguments, None);
        assert_eq!(
            arguments,
            vec![
                OsString::from("--max-old-space-size=8192"),
                server_path.clone().into(),
                OsString::from("--stdio"),
            ],
            "without execArgv the server keeps today's Node arguments"
        );

        apply_exec_argv(
            &mut arguments,
            Some(&json!({ "execArgv": ["--max-old-space-size=4096", "--expose-gc"] })),
        );
        assert_eq!(
            arguments,
            vec![
                OsString::from("--max-old-space-size=4096"),
                OsString::from("--expose-gc"),
                server_path.clone().into(),
                OsString::from("--stdio"),
            ]
        );

        let mut arguments = eslint_server_binary_arguments(&server_path);
        apply_exec_argv(&mut arguments, Some(&json!({ "execArgv": [] })));
        assert_eq!(
            arguments,
            vec![server_path.into(), OsString::from("--stdio")],
            "an empty execArgv leaves Node at its own heap limit"
        );
    }

    #[test]
    fn only_run_on_save_pulls_diagnostics_on_save_only() {
        assert!(!runs_on_save(None));
        assert!(!runs_on_save(Some(&json!({ "run": "onType" }))));
        assert!(!runs_on_save(Some(&json!({ "validate": "on" }))));
        assert!(runs_on_save(Some(&json!({ "run": "onSave" }))));
    }

    mod glob_patterns {
        use super::*;

        #[test]
        fn test_match_glob_pattern() {
            let pattern = unix_path_to_platform("/test/*/");
            let file_path = PathBuf::from(unix_path_to_platform("/test/foo/bar/file.txt"));
            let matched = match_glob_pattern(&pattern, &file_path);
            assert_eq!(matched, Some(unix_path_to_platform("/test/foo/")));
        }

        #[test]
        fn test_match_glob_pattern_globstar() {
            let pattern = unix_path_to_platform("/workspace/**/src/");
            let file_path = PathBuf::from(unix_path_to_platform(
                "/workspace/packages/core/src/index.ts",
            ));
            let matched = match_glob_pattern(&pattern, &file_path);
            assert_eq!(
                matched,
                Some(unix_path_to_platform("/workspace/packages/core/src/"))
            );
        }

        #[test]
        fn test_match_glob_pattern_no_match() {
            let pattern = unix_path_to_platform("/other/*/");
            let file_path = PathBuf::from(unix_path_to_platform("/test/foo/bar/file.txt"));
            let matched = match_glob_pattern(&pattern, &file_path);
            assert_eq!(matched, None);
        }
    }

    mod unix_style_paths {
        use super::*;

        #[test]
        fn test_working_directory_string() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::String("packages/foo".to_string())];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_absolute_path() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::String(unix_path_to_platform(
                "/workspace/packages/foo",
            ))];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_directory_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::DirectoryItem(DirectoryItem {
                directory: "packages/foo".to_string(),
                not_cwd: Some(true),
            })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                true,
            );
        }

        #[test]
        fn test_working_directory_legacy_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories =
                vec![WorkingDirectory::LegacyDirectoryItem(LegacyDirectoryItem {
                    directory: "packages/foo".to_string(),
                    change_process_cwd: false,
                })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                true,
            );
        }

        #[test]
        fn test_working_directory_pattern_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::PatternItem(PatternItem {
                pattern: "packages/*/".to_string(),
                not_cwd: Some(false),
            })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_multiple_patterns() {
            let uri = make_uri("/workspace/apps/web/src/file.ts");
            let working_directories = vec![
                WorkingDirectory::PatternItem(PatternItem {
                    pattern: "packages/*/".to_string(),
                    not_cwd: None,
                }),
                WorkingDirectory::PatternItem(PatternItem {
                    pattern: "apps/*/".to_string(),
                    not_cwd: None,
                }),
            ];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/apps/web/"),
                false,
            );
        }
    }

    mod eslint_settings {
        use super::*;
        use ::fs::FakeFs;
        use gpui::TestAppContext;

        #[test]
        fn test_ancestor_directories_for_package_local_file() {
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform(
                "/workspace/packages/web/src/index.js",
            ));

            let directories: Vec<&Path> =
                ancestor_directories(&worktree_root, Some(&requested_file)).collect();

            assert_eq!(
                directories,
                vec![
                    Path::new(&unix_path_to_platform("/workspace/packages/web/src")),
                    Path::new(&unix_path_to_platform("/workspace/packages/web")),
                    Path::new(&unix_path_to_platform("/workspace/packages")),
                    Path::new(&unix_path_to_platform("/workspace")),
                ]
            );
        }

        #[test]
        fn test_eslint_8_flat_root_repo_uses_experimental_flag() {
            let version = Version::parse("8.56.0").expect("valid ESLint version");
            let settings =
                eslint_settings_overrides_for(Some(&version), Some(EslintConfigKind::Flat));

            assert_eq!(
                settings,
                EslintSettingsOverrides {
                    use_flat_config: None,
                    experimental_use_flat_config: Some(true),
                }
            );
        }

        #[test]
        fn test_eslint_8_57_flat_repo_uses_no_override() {
            let version = Version::parse("8.57.0").expect("valid ESLint version");
            let settings =
                eslint_settings_overrides_for(Some(&version), Some(EslintConfigKind::Flat));

            assert_eq!(settings, EslintSettingsOverrides::default());
        }

        #[test]
        fn test_eslint_9_legacy_repo_uses_use_flat_config_false() {
            let version = Version::parse("9.0.0").expect("valid ESLint version");
            let settings =
                eslint_settings_overrides_for(Some(&version), Some(EslintConfigKind::Legacy));

            assert_eq!(
                settings,
                EslintSettingsOverrides {
                    use_flat_config: Some(false),
                    experimental_use_flat_config: None,
                }
            );
        }

        #[test]
        fn test_eslint_10_repo_uses_no_override() {
            let version = Version::parse("10.0.0").expect("valid ESLint version");
            let settings =
                eslint_settings_overrides_for(Some(&version), Some(EslintConfigKind::Flat));

            assert_eq!(settings, EslintSettingsOverrides::default());
        }

        #[gpui::test]
        async fn test_eslint_8_56_does_not_treat_cjs_as_flat_config(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree(
                unix_path_to_platform("/workspace"),
                json!({ "eslint.config.cjs": "" }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform("/workspace/src/index.js"));
            let version = Version::parse("8.56.0").expect("valid ESLint version");

            let config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;

            assert_eq!(config_kind, None);
        }

        #[gpui::test]
        async fn test_eslint_8_57_treats_cjs_as_flat_config(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree(
                unix_path_to_platform("/workspace"),
                json!({ "eslint.config.cjs": "" }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform("/workspace/src/index.js"));
            let version = Version::parse("8.57.0").expect("valid ESLint version");

            let config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;

            assert_eq!(config_kind, Some(EslintConfigKind::Flat));
        }

        #[gpui::test]
        async fn test_eslint_10_treats_typescript_config_as_flat_config(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree(
                unix_path_to_platform("/workspace"),
                json!({ "eslint.config.ts": "" }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform("/workspace/src/index.js"));
            let version = Version::parse("10.0.0").expect("valid ESLint version");

            let config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;

            assert_eq!(config_kind, Some(EslintConfigKind::Flat));
        }

        #[gpui::test]
        async fn test_package_local_flat_config_is_preferred_for_monorepo_file(
            cx: &mut TestAppContext,
        ) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree(
                unix_path_to_platform("/workspace"),
                json!({
                    "eslint.config.js": "",
                    "packages": {
                        "web": {
                            "eslint.config.js": ""
                        }
                    }
                }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform(
                "/workspace/packages/web/src/index.js",
            ));
            let version = Version::parse("8.56.0").expect("valid ESLint version");

            let config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;

            assert_eq!(config_kind, Some(EslintConfigKind::Flat));
        }

        #[gpui::test]
        async fn test_package_local_legacy_config_is_detected_for_eslint_9(
            cx: &mut TestAppContext,
        ) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree(
                unix_path_to_platform("/workspace"),
                json!({
                    "packages": {
                        "web": {
                            ".eslintrc.cjs": ""
                        }
                    }
                }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/workspace"));
            let requested_file = PathBuf::from(unix_path_to_platform(
                "/workspace/packages/web/src/index.js",
            ));
            let version = Version::parse("9.0.0").expect("valid ESLint version");

            let config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;

            assert_eq!(config_kind, Some(EslintConfigKind::Legacy));
        }

        async fn insert_linked_worktree_fixture(fs: &FakeFs) {
            let main_repository_root = PathBuf::from(unix_path_to_platform("/repo"));
            let git_dir = main_repository_root.join(".git/worktrees/feature");
            fs.insert_tree(
                &main_repository_root,
                json!({
                    ".git": {
                        "worktrees": {
                            "feature": {
                                "commondir": "../../",
                                "HEAD": "ref: refs/heads/feature"
                            }
                        }
                    },
                    "node_modules": {
                        "eslint": {
                            "package.json": r#"{"version": "8.57.0"}"#
                        }
                    },
                    "package.json": "{}",
                    "src": {
                        "main.rs": ""
                    }
                }),
            )
            .await;
            fs.insert_tree(
                PathBuf::from(unix_path_to_platform("/worktrees/feature")),
                json!({
                    ".git": format!("gitdir: {}", git_dir.display()),
                    "package.json": "{}",
                    "src": {
                        "index.js": ""
                    },
                    "packages": {
                        "web": {
                            "src": {
                                "index.js": ""
                            }
                        }
                    }
                }),
            )
            .await;
        }

        #[gpui::test]
        async fn test_find_installed_eslint_version_for_linked_worktree(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            insert_linked_worktree_fixture(&fs).await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/worktrees/feature"));
            let repository_version = Version::parse("8.57.0").expect("valid ESLint version");

            let root_version = find_installed_eslint_version(fs.as_ref(), &worktree_root, None)
                .await
                .expect("version lookup succeeds");
            assert_eq!(root_version, Some(repository_version.clone()));

            let nested_file = PathBuf::from(unix_path_to_platform(
                "/worktrees/feature/packages/web/src/index.js",
            ));
            let nested_version =
                find_installed_eslint_version(fs.as_ref(), &worktree_root, Some(&nested_file))
                    .await
                    .expect("version lookup succeeds");
            assert_eq!(nested_version, Some(repository_version.clone()));

            let subfolder_root =
                PathBuf::from(unix_path_to_platform("/worktrees/feature/packages/web"));
            let subfolder_version =
                find_installed_eslint_version(fs.as_ref(), &subfolder_root, None)
                    .await
                    .expect("version lookup succeeds");
            assert_eq!(subfolder_version, Some(repository_version));

            fs.insert_tree(
                PathBuf::from(unix_path_to_platform("/worktrees/feature")),
                json!({
                    "node_modules": {
                        "eslint": {
                            "package.json": r#"{"version": "9.0.0"}"#
                        }
                    }
                }),
            )
            .await;
            let local_version = find_installed_eslint_version(fs.as_ref(), &worktree_root, None)
                .await
                .expect("version lookup succeeds");
            assert_eq!(
                local_version,
                Some(Version::parse("9.0.0").expect("valid ESLint version"))
            );
        }

        #[gpui::test]
        async fn test_find_eslint_config_kind_for_linked_worktree(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            insert_linked_worktree_fixture(&fs).await;
            fs.insert_tree(
                PathBuf::from(unix_path_to_platform("/repo")),
                json!({ ".eslintrc.json": "{}" }),
            )
            .await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/worktrees/feature"));
            let requested_file = PathBuf::from(unix_path_to_platform(
                "/worktrees/feature/packages/web/src/index.js",
            ));
            let version = Version::parse("8.57.0").expect("valid ESLint version");

            let repository_config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;
            assert_eq!(repository_config_kind, Some(EslintConfigKind::Legacy));

            fs.insert_tree(
                PathBuf::from(unix_path_to_platform("/worktrees/feature/packages/web")),
                json!({ "eslint.config.js": "" }),
            )
            .await;
            let nested_config_kind = find_eslint_config_kind(
                &worktree_root,
                Some(&requested_file),
                Some(&version),
                fs.as_ref(),
            )
            .await;
            assert_eq!(nested_config_kind, Some(EslintConfigKind::Flat));
        }

        #[gpui::test]
        async fn test_eslint_node_path_for_linked_worktree(cx: &mut TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            insert_linked_worktree_fixture(&fs).await;
            let worktree_root = PathBuf::from(unix_path_to_platform("/worktrees/feature"));

            assert_eq!(
                eslint_node_path(fs.as_ref(), &worktree_root).await,
                Some(PathBuf::from(unix_path_to_platform("/repo/node_modules")))
            );

            fs.insert_tree(
                PathBuf::from(unix_path_to_platform("/worktrees/feature")),
                json!({
                    "node_modules": {
                        "eslint": {
                            "package.json": r#"{"version": "9.0.0"}"#
                        }
                    }
                }),
            )
            .await;

            assert_eq!(eslint_node_path(fs.as_ref(), &worktree_root).await, None);

            let subfolder_root =
                PathBuf::from(unix_path_to_platform("/worktrees/feature/packages/web"));
            assert_eq!(
                eslint_node_path(fs.as_ref(), &subfolder_root).await,
                Some(PathBuf::from(unix_path_to_platform(
                    "/worktrees/feature/node_modules"
                )))
            );
        }
    }

    #[cfg(windows)]
    mod windows_style_paths {
        use super::*;

        #[test]
        fn test_working_directory_string() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::String("packages\\foo".to_string())];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_absolute_path() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::String(
                unix_path_to_platform("/workspace/packages/foo").replace('/', "\\"),
            )];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_directory_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::DirectoryItem(DirectoryItem {
                directory: "packages\\foo".to_string(),
                not_cwd: Some(true),
            })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                true,
            );
        }

        #[test]
        fn test_working_directory_legacy_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories =
                vec![WorkingDirectory::LegacyDirectoryItem(LegacyDirectoryItem {
                    directory: "packages\\foo".to_string(),
                    change_process_cwd: false,
                })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                true,
            );
        }

        #[test]
        fn test_working_directory_pattern_item() {
            let uri = make_uri("/workspace/packages/foo/src/file.ts");
            let working_directories = vec![WorkingDirectory::PatternItem(PatternItem {
                pattern: "packages\\*\\".to_string(),
                not_cwd: Some(false),
            })];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/packages/foo/"),
                false,
            );
        }

        #[test]
        fn test_working_directory_multiple_patterns() {
            let uri = make_uri("/workspace/apps/web/src/file.ts");
            let working_directories = vec![
                WorkingDirectory::PatternItem(PatternItem {
                    pattern: "packages\\*\\".to_string(),
                    not_cwd: None,
                }),
                WorkingDirectory::PatternItem(PatternItem {
                    pattern: "apps\\*\\".to_string(),
                    not_cwd: None,
                }),
            ];
            let workspace_folder = PathBuf::from(unix_path_to_platform("/workspace"));

            let result = determine_working_directory(uri, working_directories, workspace_folder);
            assert_directory_result(
                result,
                &unix_path_to_platform("/workspace/apps/web/"),
                false,
            );
        }
    }

    /// Converts a Unix-style path to a platform-specific path.
    /// On Windows, converts "/workspace/foo/bar" to "C:\workspace\foo\bar"
    /// On Unix, returns the path unchanged.
    fn unix_path_to_platform(path: &str) -> String {
        #[cfg(windows)]
        {
            if path.starts_with('/') {
                format!("C:{}", path.replace('/', "\\"))
            } else {
                path.replace('/', "\\")
            }
        }
        #[cfg(not(windows))]
        {
            path.to_string()
        }
    }

    fn make_uri(path: &str) -> Uri {
        let platform_path = unix_path_to_platform(path);
        Uri::from_file_path(&platform_path).unwrap()
    }

    fn assert_directory_result(
        result: Option<ResultWorkingDirectory>,
        expected_directory: &str,
        expected_not_cwd: bool,
    ) {
        match result {
            Some(ResultWorkingDirectory::DirectoryItem(item)) => {
                assert_eq!(item.directory, expected_directory);
                assert_eq!(item.not_cwd, Some(expected_not_cwd));
            }
            other => panic!("Expected DirectoryItem, got {:?}", other),
        }
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use ::fs::FakeFs;
    use futures::FutureExt as _;
    use gpui::TestAppContext;
    use project::Project;
    use settings::SettingsStore;
    use std::collections::BTreeSet;
    use std::path::MAIN_SEPARATOR;
    use std::str::FromStr as _;
    use util::{path, rel_path::rel_path};

    fn version(text: &str) -> Version {
        Version::parse(text).expect("valid version")
    }

    #[test]
    fn flat_config_names_without_version_are_empty() {
        assert!(flat_config_file_names(None).is_empty());
    }

    #[test]
    fn flat_config_names_for_eslint_8_20_are_empty() {
        assert!(flat_config_file_names(Some(&version("8.20.0"))).is_empty());
    }

    #[test]
    fn flat_config_names_for_eslint_8_21_include_only_js() {
        assert_eq!(
            flat_config_file_names(Some(&version("8.21.0"))),
            &["eslint.config.js"]
        );
        assert_eq!(
            flat_config_file_names(Some(&version("8.56.2"))),
            &["eslint.config.js"]
        );
    }

    #[test]
    fn flat_config_names_for_eslint_8_57_add_mjs_and_cjs() {
        assert_eq!(
            flat_config_file_names(Some(&version("8.57.0"))),
            &["eslint.config.js", "eslint.config.mjs", "eslint.config.cjs"]
        );
    }

    #[test]
    fn flat_config_names_for_eslint_9_match_8_57() {
        assert_eq!(
            flat_config_file_names(Some(&version("9.12.0"))),
            &["eslint.config.js", "eslint.config.mjs", "eslint.config.cjs"]
        );
    }

    #[test]
    fn flat_config_names_for_eslint_10_include_typescript_configs() {
        let names = flat_config_file_names(Some(&version("10.0.0")));
        assert!(names.contains(&"eslint.config.ts"));
        assert!(names.contains(&"eslint.config.cts"));
        assert!(names.contains(&"eslint.config.mts"));
        assert_eq!(names.len(), 6);
    }

    #[test]
    fn flat_config_names_for_eslint_11_match_eslint_10() {
        assert_eq!(
            flat_config_file_names(Some(&version("11.3.0"))),
            flat_config_file_names(Some(&version("10.0.0")))
        );
    }

    #[test]
    fn eslint_overrides_without_version_are_empty() {
        assert_eq!(
            eslint_settings_overrides_for(None, Some(EslintConfigKind::Flat)),
            EslintSettingsOverrides::default()
        );
        assert_eq!(
            eslint_settings_overrides_for(None, Some(EslintConfigKind::Legacy)),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn eslint_overrides_8_20_flat_is_empty() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("8.20.0")), Some(EslintConfigKind::Flat)),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn eslint_overrides_8_21_flat_sets_experimental_flag() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("8.21.0")), Some(EslintConfigKind::Flat)),
            EslintSettingsOverrides {
                use_flat_config: None,
                experimental_use_flat_config: Some(true),
            }
        );
    }

    #[test]
    fn eslint_overrides_8_56_flat_sets_experimental_flag() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("8.56.0")), Some(EslintConfigKind::Flat)),
            EslintSettingsOverrides {
                use_flat_config: None,
                experimental_use_flat_config: Some(true),
            }
        );
    }

    #[test]
    fn eslint_overrides_8_56_legacy_is_empty() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("8.56.0")), Some(EslintConfigKind::Legacy)),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn eslint_overrides_9_legacy_sets_use_flat_false() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("9.1.0")), Some(EslintConfigKind::Legacy)),
            EslintSettingsOverrides {
                use_flat_config: Some(false),
                experimental_use_flat_config: None,
            }
        );
    }

    #[test]
    fn eslint_overrides_9_flat_is_empty() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("9.0.0")), Some(EslintConfigKind::Flat)),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn eslint_overrides_10_legacy_is_empty() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("10.0.0")), Some(EslintConfigKind::Legacy)),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn eslint_overrides_no_config_kind_is_empty() {
        assert_eq!(
            eslint_settings_overrides_for(Some(&version("9.0.0")), None),
            EslintSettingsOverrides::default()
        );
    }

    #[test]
    fn apply_overrides_without_flags_leaves_configuration_unchanged() {
        let mut configuration = json!({"rules": {"semi": "error"}});
        EslintSettingsOverrides::default().apply_to(&mut configuration);
        assert_eq!(configuration, json!({"rules": {"semi": "error"}}));
    }

    #[test]
    fn apply_overrides_sets_use_flat_config_true() {
        let mut configuration = json!({"existing": true});
        EslintSettingsOverrides {
            use_flat_config: Some(true),
            experimental_use_flat_config: None,
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration["useFlatConfig"], true);
        assert_eq!(configuration["existing"], true);
    }

    #[test]
    fn apply_overrides_sets_use_flat_config_false() {
        let mut configuration = json!({});
        EslintSettingsOverrides {
            use_flat_config: Some(false),
            experimental_use_flat_config: None,
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration["useFlatConfig"], false);
    }

    #[test]
    fn apply_overrides_creates_experimental_section() {
        let mut configuration = json!({});
        EslintSettingsOverrides {
            use_flat_config: None,
            experimental_use_flat_config: Some(true),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration["experimental"]["useFlatConfig"], true);
    }

    #[test]
    fn apply_overrides_preserves_existing_experimental_keys() {
        let mut configuration = json!({"experimental": {"other": 1}});
        EslintSettingsOverrides {
            use_flat_config: None,
            experimental_use_flat_config: Some(true),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration["experimental"]["other"], 1);
        assert_eq!(configuration["experimental"]["useFlatConfig"], true);
    }

    #[test]
    fn apply_overrides_does_not_replace_non_object_experimental_section() {
        let mut configuration = json!({"experimental": "custom"});
        EslintSettingsOverrides {
            use_flat_config: None,
            experimental_use_flat_config: Some(true),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration, json!({"experimental": "custom"}));
    }

    #[test]
    fn apply_overrides_on_non_object_root_changes_nothing() {
        let mut configuration = json!([1, 2, 3]);
        EslintSettingsOverrides {
            use_flat_config: Some(true),
            experimental_use_flat_config: Some(true),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration, json!([1, 2, 3]));
    }

    #[test]
    fn apply_overrides_applies_both_flags_together() {
        let mut configuration = json!({});
        EslintSettingsOverrides {
            use_flat_config: Some(false),
            experimental_use_flat_config: Some(false),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration["useFlatConfig"], false);
        assert_eq!(configuration["experimental"]["useFlatConfig"], false);
    }

    #[test]
    fn apply_overrides_flags_only_affect_object_roots() {
        let mut configuration = json!(null);
        EslintSettingsOverrides {
            use_flat_config: Some(true),
            experimental_use_flat_config: Some(true),
        }
        .apply_to(&mut configuration);
        assert_eq!(configuration, json!(null));
    }

    #[gpui::test]
    async fn each_folder_with_an_open_file_runs_its_own_eslint_server(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let mut settings_store = SettingsStore::test(cx);
            settings_store
                .set_user_settings(
                    r#"{ "languages": { "TypeScript": { "language_servers": ["eslint"] } } }"#,
                    cx,
                )
                .unwrap();
            cx.set_global(settings_store);
            release_channel::init(Version::new(0, 0, 0), cx);
        });
        let fs = FakeFs::new(cx.executor());
        fs.insert_tree(
            path!("/repository"),
            json!({
                ".git": {},
                "node_modules": { "eslint": { "package.json": r#"{ "version": "9.39.5" }"# } },
                "eslint.config.mjs": "",
                "main.ts": "",
                "worktrees": { "feature": { "eslint.config.mjs": "", "main.ts": "" } },
            }),
        )
        .await;
        let project = Project::test(
            fs.clone(),
            [
                path!("/repository").as_ref(),
                path!("/repository/worktrees/feature").as_ref(),
            ],
            cx,
        )
        .await;
        let languages = project.read_with(cx, |project, _| project.languages().clone());
        cx.update(|cx| {
            crate::init(languages.clone(), fs, NodeRuntime::unavailable(), cx);
        });
        let mut started_servers = languages.register_fake_lsp_server(
            EsLintLspAdapter::SERVER_NAME,
            lsp::ServerCapabilities {
                workspace: Some(lsp::WorkspaceServerCapabilities {
                    workspace_folders: Some(lsp::WorkspaceFoldersServerCapabilities {
                        supported: Some(true),
                        change_notifications: Some(lsp::OneOf::Left(true)),
                    }),
                    file_operations: None,
                }),
                ..lsp::ServerCapabilities::default()
            },
            None,
        );

        cx.run_until_parked();
        assert!(
            started_servers.next().now_or_never().is_none(),
            "a folder without an open file runs no server"
        );

        let mut handles = Vec::new();
        for folder in [path!("/repository"), path!("/repository/worktrees/feature")] {
            // Looked up by its absolute path, the nested file would open in the repository's folder.
            let folder_id = project.read_with(cx, |project, cx| {
                project
                    .worktrees(cx)
                    .find(|worktree| worktree.read(cx).abs_path().as_ref() == Path::new(folder))
                    .expect("both folders are open")
                    .read(cx)
                    .id()
            });
            handles.push(
                project
                    .update(cx, |project, cx| {
                        project.open_buffer_with_lsp((folder_id, rel_path("main.ts")), cx)
                    })
                    .await
                    .unwrap(),
            );
            cx.run_until_parked();

            let server = started_servers
                .next()
                .now_or_never()
                .flatten()
                .expect("typescript-eslint, loaded once for both folders, refuses to lint the second one, so each needs its own server");
            assert_eq!(
                server.server.workspace_folders(),
                BTreeSet::from([Uri::from_file_path(folder).unwrap()])
            );
            assert!(
                started_servers.next().now_or_never().is_none(),
                "opening a file starts the server of its folder only"
            );
        }
    }

    #[gpui::test]
    fn eslint_adapter_reports_identity_and_open_file_projects(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        assert_eq!(adapter.name(), LanguageServerName::new_static("eslint"));
        assert!(adapter.finds_projects_from_open_files());
    }

    #[gpui::test]
    fn eslint_adapter_offers_quick_fixes_and_fix_all(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        let kinds = adapter.code_action_kinds().unwrap_or_default();
        assert!(kinds.contains(&CodeActionKind::QUICKFIX));
        assert!(kinds.contains(&CodeActionKind::new("source.fixAll.eslint")));
    }

    #[gpui::test]
    fn eslint_adapter_uses_constant_pull_delay(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        assert_eq!(
            adapter.diagnostics_pull_delay(),
            Some(Duration::from_millis(300))
        );
    }

    #[gpui::test]
    fn eslint_adapter_registers_client_file_watchers(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        let watchers = adapter.client_file_watchers();
        assert_eq!(watchers.len(), CLIENT_FILE_WATCHER_GLOBS.len());
        for (watcher, glob) in watchers.iter().zip(CLIENT_FILE_WATCHER_GLOBS) {
            assert_eq!(
                watcher.glob_pattern,
                lsp::GlobPattern::String((*glob).to_string())
            );
            assert!(watcher.kind.is_none());
        }
    }

    #[gpui::test]
    fn eslint_adapter_pulls_diagnostics_only_on_save_setting(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        assert!(adapter.pulls_diagnostics_only_on_save(Some(&json!({"run": "onSave"}))));
        assert!(!adapter.pulls_diagnostics_only_on_save(Some(&json!({"run": "onType"}))));
        assert!(!adapter.pulls_diagnostics_only_on_save(None));
    }

    #[gpui::test]
    fn eslint_adapter_applies_exec_argv_to_binary(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        let server_path = Path::new("/container/vscode-eslint/server/out/eslintServer.js");
        let mut binary = LanguageServerBinary {
            path: PathBuf::from("/node/bin/node"),
            env: None,
            arguments: eslint_server_binary_arguments(server_path),
        };
        adapter.apply_settings_to_server_binary(
            &mut binary,
            Some(&json!({"execArgv": ["--expose-gc"]})),
        );
        assert_eq!(
            binary.arguments,
            vec![
                OsString::from("--expose-gc"),
                server_path.into(),
                OsString::from("--stdio"),
            ]
        );
    }

    #[gpui::test]
    fn eslint_adapter_without_settings_keeps_default_node_arguments(cx: &mut TestAppContext) {
        let adapter = EsLintLspAdapter::new(NodeRuntime::unavailable(), FakeFs::new(cx.executor()));
        let server_path = Path::new("/container/vscode-eslint/server/out/eslintServer.js");
        let mut binary = LanguageServerBinary {
            path: PathBuf::from("/node/bin/node"),
            env: None,
            arguments: eslint_server_binary_arguments(server_path),
        };
        let expected = binary.arguments.clone();
        adapter.apply_settings_to_server_binary(&mut binary, None);
        assert_eq!(binary.arguments, expected);
    }

    #[test]
    fn eslint_destination_path_includes_current_version() {
        let path = EsLintLspAdapter::build_destination_path(Path::new("/servers"));
        assert_eq!(path, PathBuf::from("/servers/vscode-eslint-3.0.24"));
    }

    #[test]
    fn ancestor_directories_starts_at_file_parent() {
        let root = Path::new("/workspace");
        let file = Path::new("/workspace/packages/web/src/index.ts");
        let directories: Vec<_> = ancestor_directories(root, Some(file)).collect();
        assert_eq!(
            directories,
            vec![
                Path::new("/workspace/packages/web/src"),
                Path::new("/workspace/packages/web"),
                Path::new("/workspace/packages"),
                Path::new("/workspace"),
            ]
        );
    }

    #[test]
    fn ancestor_directories_ignores_file_outside_worktree() {
        let root = Path::new("/workspace");
        let file = Path::new("/other/index.ts");
        let directories: Vec<_> = ancestor_directories(root, Some(file)).collect();
        assert_eq!(directories, vec![Path::new("/workspace")]);
    }

    #[test]
    fn ancestor_directories_without_file_starts_at_root() {
        let root = Path::new("/workspace");
        let directories: Vec<_> = ancestor_directories(root, None).collect();
        assert_eq!(directories, vec![Path::new("/workspace")]);
    }

    #[test]
    fn ancestor_directories_includes_root_for_root_file() {
        let root = Path::new("/workspace");
        let file = Path::new("/workspace/index.ts");
        let directories: Vec<_> = ancestor_directories(root, Some(file)).collect();
        assert_eq!(directories, vec![Path::new("/workspace")]);
    }

    #[test]
    fn normalize_path_separators_keeps_unix_paths_unchanged() {
        assert_eq!(normalize_path_separators("/a/b/c"), "/a/b/c");
        assert_eq!(normalize_path_separators("a\\b"), "a\\b");
    }

    fn make_file_uri(path: &str) -> Uri {
        Uri::from_file_path(path).expect("file uri")
    }

    #[test]
    fn working_directory_mode_item_is_returned_directly() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::ModeItem(ModeItem {
                mode: ModeEnum::Auto,
            })],
            PathBuf::from("/workspace"),
        );
        assert!(matches!(
            result,
            Some(ResultWorkingDirectory::ModeItem(ModeItem {
                mode: ModeEnum::Auto
            }))
        ));
    }

    #[test]
    fn working_directory_mode_item_beats_later_directory_item() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![
                WorkingDirectory::ModeItem(ModeItem {
                    mode: ModeEnum::Location,
                }),
                WorkingDirectory::String("packages/foo".to_string()),
            ],
            PathBuf::from("/workspace"),
        );
        match result {
            Some(ResultWorkingDirectory::DirectoryItem(item)) => {
                assert_eq!(
                    item.directory,
                    format!("/workspace/packages/foo{MAIN_SEPARATOR}")
                );
            }
            other => panic!("expected directory item, got {other:?}"),
        }
    }

    #[test]
    fn working_directory_longest_matching_directory_wins() {
        let uri = make_file_uri("/workspace/packages/web/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![
                WorkingDirectory::String(format!("packages{MAIN_SEPARATOR}")),
                WorkingDirectory::String(format!("packages{MAIN_SEPARATOR}web")),
            ],
            PathBuf::from("/workspace"),
        );
        match result {
            Some(ResultWorkingDirectory::DirectoryItem(item)) => {
                assert_eq!(
                    item.directory,
                    format!("/workspace/packages{MAIN_SEPARATOR}web{MAIN_SEPARATOR}")
                );
                assert_eq!(item.not_cwd, Some(false));
            }
            other => panic!("expected directory item, got {other:?}"),
        }
    }

    #[test]
    fn working_directory_non_matching_directory_returns_none() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::String("other".to_string())],
            PathBuf::from("/workspace"),
        );
        assert!(result.is_none());
    }

    #[test]
    fn working_directory_empty_pattern_is_ignored() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::PatternItem(PatternItem {
                pattern: String::new(),
                not_cwd: None,
            })],
            PathBuf::from("/workspace"),
        );
        assert!(result.is_none());
    }

    #[test]
    fn working_directory_absolute_directory_item_keeps_not_cwd() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::DirectoryItem(DirectoryItem {
                directory: format!(
                    "{MAIN_SEPARATOR}workspace{MAIN_SEPARATOR}packages{MAIN_SEPARATOR}foo"
                ),
                not_cwd: Some(true),
            })],
            PathBuf::from("/workspace"),
        );
        match result {
            Some(ResultWorkingDirectory::DirectoryItem(item)) => {
                assert_eq!(
                    item.directory,
                    format!(
                        "{MAIN_SEPARATOR}workspace{MAIN_SEPARATOR}packages{MAIN_SEPARATOR}foo{MAIN_SEPARATOR}"
                    )
                );
                assert_eq!(item.not_cwd, Some(true));
            }
            other => panic!("expected directory item, got {other:?}"),
        }
    }

    #[test]
    fn working_directory_absolute_pattern_matches_by_glob() {
        let uri = make_file_uri("/workspace/packages/foo/src/file.ts");
        let pattern = format!(
            "{MAIN_SEPARATOR}workspace{MAIN_SEPARATOR}packages{MAIN_SEPARATOR}*{MAIN_SEPARATOR}"
        );
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::PatternItem(PatternItem {
                pattern,
                not_cwd: Some(false),
            })],
            PathBuf::from("/workspace"),
        );
        match result {
            Some(ResultWorkingDirectory::DirectoryItem(item)) => {
                assert_eq!(
                    item.directory,
                    format!("/workspace/packages/foo{MAIN_SEPARATOR}")
                );
            }
            other => panic!("expected directory item, got {other:?}"),
        }
    }

    #[test]
    fn working_directory_ignores_directory_items_for_non_file_uris() {
        let uri = lsp::Uri::from_str("untitled:Untitled-1").expect("untitled uri");
        let result = determine_working_directory(
            uri,
            vec![WorkingDirectory::String("packages/foo".to_string())],
            PathBuf::from("/workspace"),
        );
        assert!(result.is_none());
    }
}
