use anyhow::Result;
use async_trait::async_trait;
use collections::HashMap;
use gpui::AsyncApp;
use language::{
    LanguageName, LspAdapter, LspAdapterDelegate, LspInstaller, PromptResponseContext, Toolchain,
    language_settings::AllLanguageSettings,
};
use lsp::{CodeActionKind, LanguageServerBinary, LanguageServerName, Uri};
use node_runtime::{NodeRuntime, VersionStrategy};
use project::{Fs, lsp_store::language_server_settings};
use semver::Version;
use serde_json::{Value, json};
use settings::{Settings, SettingsLocation, update_settings_file};
use std::{
    ffi::OsString,
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
};
use util::{
    ResultExt, maybe, merge_json_value_into,
    rel_path::{RelPath, RelPathBuf},
};

use crate::tsgo::{
    TSSERVER_LIBRARY, completion_label, editor_features_configuration, enhance_diagnostic_message,
    find_project_typescript,
};

const SERVER_NAME: LanguageServerName = LanguageServerName::new_static("vtsls");
const PACKAGE_NAME: &str = "@vtsls/language-server";
const SERVER_PATH: &str = "node_modules/@vtsls/language-server/bin/vtsls.js";
const ACTION_ALWAYS: &str = "Always";
const ACTION_NEVER: &str = "Never";
const UPDATE_IMPORTS_MESSAGE_PATTERN: &str = "Update imports for";

fn server_binary_arguments(server_path: &Path) -> Vec<OsString> {
    vec![server_path.into(), "--stdio".into()]
}

/// vtsls runs the `tsserver` of a project whose TypeScript tsgo cannot stand in for, so its types
/// are checked by the TypeScript it builds with; tsgo checks every other project.
pub struct VtslsLspAdapter {
    node: NodeRuntime,
    fs: Arc<dyn Fs>,
}

impl VtslsLspAdapter {
    pub fn new(node: NodeRuntime, fs: Arc<dyn Fs>) -> Self {
        Self { node, fs }
    }
}

/// The settings vtsls reads besides the ones it shares with tsgo. `tsdk` points at the project's
/// own TypeScript, which vtsls would otherwise only find at the root of a workspace folder.
fn workspace_configuration_for(
    tsdk: Option<&Path>,
    typescript_format: Value,
    javascript_format: Value,
    override_options: Option<Value>,
) -> Value {
    let editor_features = editor_features_configuration();
    let mut typescript = editor_features.clone();
    merge_json_value_into(
        json!({
            "tsdk": tsdk,
            // tsserver exits when its heap reaches this, so it is the ceiling a large monorepo
            // needs, not what a project uses.
            "tsserver": { "maxTsServerMemory": 8192 },
            // The project installs its own `@types`; acquiring typings runs a second Node
            // process that downloads packages into a global cache.
            "disableAutomaticTypeAcquisition": true,
        }),
        &mut typescript,
    );
    let mut configuration = json!({
        "typescript": typescript,
        "javascript": editor_features,
        "vtsls": {
            "typescript": { "format": typescript_format },
            "javascript": { "format": javascript_format },
            // tsserver sends every completion entry of the program, auto-imports included;
            // matching on the server sends only the best ones.
            "experimental": {
                "completion": {
                    "enableServerSideFuzzyMatch": true,
                    "entriesLimit": 5000,
                }
            },
            "autoUseWorkspaceTsdk": true,
        },
    });
    if let Some(override_options) = override_options {
        merge_json_value_into(override_options, &mut configuration);
    }
    configuration
}

fn scoped_configuration_paths(
    requested_uri: Option<&Uri>,
    worktree_root: &Path,
) -> (RelPathBuf, RelPathBuf) {
    let requested_path = requested_uri
        .filter(|uri| uri.scheme() == "file")
        .and_then(|uri| uri.to_file_path().ok())
        .and_then(|path| {
            path.strip_prefix(worktree_root)
                .ok()
                .and_then(|path| RelPath::from_unix_str(&path).ok().map(ToOwned::to_owned))
        })
        .filter(|path| !path.is_empty());
    let typescript_path = requested_path.clone().unwrap_or_else(|| {
        RelPath::from_unix_str("file.ts")
            .unwrap_or(RelPath::empty())
            .to_owned()
    });
    let javascript_path = requested_path.unwrap_or_else(|| {
        RelPath::from_unix_str("file.js")
            .unwrap_or(RelPath::empty())
            .to_owned()
    });
    (typescript_path, javascript_path)
}

impl LspInstaller for VtslsLspAdapter {
    type BinaryVersion = Version;

    async fn fetch_latest_server_version(
        &self,
        _: &Arc<dyn LspAdapterDelegate>,
        _: bool,
        _: &mut AsyncApp,
    ) -> Result<Self::BinaryVersion> {
        self.node.npm_package_latest_version(PACKAGE_NAME).await
    }

    async fn check_if_user_installed(
        &self,
        delegate: &Arc<dyn LspAdapterDelegate>,
        _: Option<Toolchain>,
        _: &AsyncApp,
    ) -> Option<LanguageServerBinary> {
        let path = delegate.which(SERVER_NAME.as_ref()).await?;
        let env = delegate.shell_env().await;
        Some(LanguageServerBinary {
            path,
            arguments: vec!["--stdio".into()],
            env: Some(env),
        })
    }

    fn fetch_server_binary(
        &self,
        _latest_version: Self::BinaryVersion,
        container_dir: PathBuf,
        _: &Arc<dyn LspAdapterDelegate>,
    ) -> impl Send + Future<Output = Result<LanguageServerBinary>> + use<> {
        let node = self.node.clone();

        async move {
            let server_path = container_dir.join(SERVER_PATH);
            node.npm_install_latest_packages(&container_dir, &[PACKAGE_NAME])
                .await?;
            Ok(LanguageServerBinary {
                path: node.binary_path().await?,
                env: None,
                arguments: server_binary_arguments(&server_path),
            })
        }
    }

    fn check_if_version_installed(
        &self,
        version: &Self::BinaryVersion,
        container_dir: &PathBuf,
        _: &Arc<dyn LspAdapterDelegate>,
    ) -> impl Send + Future<Output = Option<LanguageServerBinary>> + use<> {
        let node = self.node.clone();
        let version = version.clone();
        let container_dir = container_dir.clone();

        async move {
            let server_path = container_dir.join(SERVER_PATH);
            if node
                .should_install_npm_package(
                    PACKAGE_NAME,
                    &server_path,
                    &container_dir,
                    VersionStrategy::Latest(&version),
                )
                .await
            {
                return None;
            }
            Some(LanguageServerBinary {
                path: node.binary_path().await.log_err()?,
                env: None,
                arguments: server_binary_arguments(&server_path),
            })
        }
    }

    async fn cached_server_binary(
        &self,
        container_dir: PathBuf,
        _: &dyn LspAdapterDelegate,
    ) -> Option<LanguageServerBinary> {
        maybe!(async {
            let server_path = container_dir.join(SERVER_PATH);
            anyhow::ensure!(
                server_path.exists(),
                "missing executable in directory {container_dir:?}"
            );
            Ok(LanguageServerBinary {
                path: self.node.binary_path().await?,
                env: None,
                arguments: server_binary_arguments(&server_path),
            })
        })
        .await
        .log_err()
    }
}

#[async_trait(?Send)]
impl LspAdapter for VtslsLspAdapter {
    fn name(&self) -> LanguageServerName {
        SERVER_NAME
    }

    /// tsserver learns about installed, upgraded and removed packages only from the changes
    /// inside `node_modules` its watchers ask for.
    fn watches_excluded_directories(&self) -> bool {
        true
    }

    /// tsserver opens the `tsconfig.json` above each file it is given.
    fn finds_projects_from_open_files(&self) -> bool {
        true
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

    async fn workspace_configuration(
        self: Arc<Self>,
        delegate: &Arc<dyn LspAdapterDelegate>,
        _: Option<Toolchain>,
        requested_uri: Option<Uri>,
        cx: &mut AsyncApp,
    ) -> Result<Value> {
        let mut tsdk = find_project_typescript(self.fs.as_ref(), delegate.worktree_root_path())
            .await
            .map(|typescript| typescript.directory.join("lib"));
        // TypeScript 7 has no `tsserver`; vtsls then runs the TypeScript it bundles.
        if let Some(lib) = &tsdk
            && !self.fs.is_file(&lib.join(TSSERVER_LIBRARY)).await
        {
            tsdk = None;
        }

        // `.editorconfig` sections match file paths, so none of them apply to the worktree root,
        // and vtsls keeps one value per language.
        let (typescript_path, javascript_path) =
            scoped_configuration_paths(requested_uri.as_ref(), delegate.worktree_root_path());
        let (typescript_format, javascript_format, override_options) = cx.update(|cx| {
            let format_settings = |language_name: &'static str, path: &RelPath| {
                let location = Some(SettingsLocation {
                    worktree_id: delegate.worktree_id(),
                    path,
                });
                let language_settings = AllLanguageSettings::get(location, cx).language(
                    location,
                    Some(&LanguageName::new_static(language_name)),
                    cx,
                );
                json!({
                    "indentSize": language_settings.tab_size,
                    "tabSize": language_settings.tab_size,
                    "convertTabsToSpaces": !language_settings.hard_tabs,
                })
            };
            (
                format_settings("TypeScript", &typescript_path),
                format_settings("JavaScript", &javascript_path),
                language_server_settings(delegate.as_ref(), &SERVER_NAME, cx)
                    .and_then(|settings| settings.settings.clone()),
            )
        });

        Ok(workspace_configuration_for(
            tsdk.as_deref(),
            typescript_format,
            javascript_format,
            override_options,
        ))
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

    /// "Always" and "Never" in tsserver's prompt to update imports after a file moves are kept
    /// in the user's settings, as VS Code keeps them.
    fn process_prompt_response(&self, context: &PromptResponseContext, cx: &mut AsyncApp) {
        if !context.message.contains(UPDATE_IMPORTS_MESSAGE_PATTERN) {
            return;
        }
        let setting_value = match context.selected_action.title.as_str() {
            ACTION_ALWAYS => "always",
            ACTION_NEVER => "never",
            _ => return,
        };
        let settings = json!({
            "typescript": { "updateImportsOnFileMove": { "enabled": setting_value } },
            "javascript": { "updateImportsOnFileMove": { "enabled": setting_value } },
        });
        cx.update(|cx| {
            update_settings_file(self.fs.clone(), cx, move |content, _| {
                let lsp_settings = content
                    .project
                    .lsp
                    .0
                    .entry(SERVER_NAME.0.as_ref().into())
                    .or_default();
                match &mut lsp_settings.settings {
                    Some(existing) => merge_json_value_into(settings, existing),
                    None => lsp_settings.settings = Some(settings),
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::workspace_configuration_for;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn vtsls_runs_the_projects_tsserver_with_the_features_tsgo_has() {
        let format = json!({ "tabSize": 2 });
        let configuration = workspace_configuration_for(
            Some(Path::new("/repo/node_modules/typescript/lib")),
            format.clone(),
            format,
            Some(
                json!({ "typescript": { "inlayHints": { "enumMemberValues": { "enabled": false } } } }),
            ),
        );
        assert_eq!(
            configuration["typescript"]["tsdk"],
            "/repo/node_modules/typescript/lib"
        );
        assert_eq!(
            configuration["typescript"]["disableAutomaticTypeAcquisition"],
            true
        );
        assert_eq!(
            configuration["javascript"]["referencesCodeLens"]["showOnAllFunctions"],
            true
        );
        assert_eq!(
            configuration["vtsls"]["experimental"]["completion"]["enableServerSideFuzzyMatch"],
            true
        );
        assert_eq!(
            configuration["typescript"]["inlayHints"]["enumMemberValues"]["enabled"], false,
            "the user's `lsp.vtsls.settings` win"
        );
        assert_eq!(
            configuration["typescript"]["inlayHints"]["parameterNames"]["enabled"],
            "literals"
        );
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;
    use lsp::CompletionItemKind;
    use serde_json::json;

    #[gpui::test]
    fn vtsls_is_started_for_open_files_and_knows_the_language_ids(cx: &mut gpui::TestAppContext) {
        let adapter =
            VtslsLspAdapter::new(NodeRuntime::unavailable(), ::fs::FakeFs::new(cx.executor()));
        assert!(adapter.finds_projects_from_open_files());
        assert!(adapter.watches_excluded_directories());
        let kinds = adapter.code_action_kinds().unwrap_or_default();
        assert!(kinds.contains(&CodeActionKind::QUICKFIX));
        assert!(kinds.contains(&CodeActionKind::REFACTOR_EXTRACT));
        let ids = adapter.language_ids();
        assert_eq!(
            ids.get(&LanguageName::new_static("TSX"))
                .map(String::as_str),
            Some("typescriptreact")
        );
    }

    #[test]
    fn each_language_keeps_its_own_format_settings() {
        let typescript = json!({ "tabSize": 4 });
        let javascript = json!({ "tabSize": 2 });

        let configuration =
            workspace_configuration_for(None, typescript.clone(), javascript.clone(), None);

        assert_eq!(configuration["typescript"]["tsdk"], Value::Null);
        assert_eq!(configuration["vtsls"]["typescript"]["format"], typescript);
        assert_eq!(configuration["vtsls"]["javascript"]["format"], javascript);
    }

    #[test]
    fn settings_are_read_for_the_requested_file_only_inside_the_worktree() {
        let root = Path::new("/repo");
        for (uri, expected) in [
            ("file:///repo/src/main.ts", Some("src/main.ts")),
            ("file:///repo/src/my%20file.ts", Some("src/my file.ts")),
            ("file:///repo", None),
            ("file:///other/src/main.ts", None),
            ("file:///repo-old/src/main.ts", None),
            ("untitled:Untitled-1", None),
            (
                "file:///repo/src/%40scope/pkg.ts",
                Some("src/@scope/pkg.ts"),
            ),
            (
                "file:///repo/src/%5Bid%5D%20(1).tsx",
                Some("src/[id] (1).tsx"),
            ),
            ("file:///repo/src/a%2Bb%3Bc.ts", Some("src/a+b;c.ts")),
            (
                "file:///repo/src/caf%C3%A9/%E6%97%A5%E6%9C%AC.ts",
                Some("src/café/日本.ts"),
            ),
            ("file:///repo/./a/b/../c.ts", Some("a/c.ts")),
            ("file:///repo/src/../../outside.ts", None),
            ("file:///repo/a/b/%2e%2e/%2e%2e/%2e%2e/outside.ts", None),
            ("https://example.com/repo/file.ts", None),
            ("git:/repo/src/main.ts?HEAD", None),
            ("vscode-notebook-cell:/repo/notebook.ipynb#cell1", None),
            ("data:text/plain;base64,SGVsbG8=", None),
        ] {
            let parsed: lsp::Uri = uri.parse().unwrap();
            let (typescript_path, javascript_path) =
                scoped_configuration_paths(Some(&parsed), root);

            assert_eq!(
                typescript_path.as_unix_str(),
                expected.unwrap_or("file.ts"),
                "{uri}"
            );
            assert_eq!(
                javascript_path.as_unix_str(),
                expected.unwrap_or("file.js"),
                "{uri}"
            );
        }

        let (typescript_path, javascript_path) = scoped_configuration_paths(None, root);
        assert_eq!(typescript_path.as_unix_str(), "file.ts");
        assert_eq!(javascript_path.as_unix_str(), "file.js");
    }

    #[test]
    fn a_completion_is_labelled_with_its_description_and_filtered_by_its_filter_text() {
        let language = crate::language(
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        );
        language.set_theme(&theme::SyntaxTheme::new_test([(
            "type",
            gpui::Hsla::blue(),
        )]));
        let class = lsp::CompletionItem {
            label: "Widget".to_string(),
            kind: Some(CompletionItemKind::CLASS),
            label_details: Some(lsp::CompletionItemLabelDetails {
                detail: None,
                description: Some("class Widget".to_string()),
            }),
            ..Default::default()
        };

        let label = completion_label(&class, &language).expect("label");
        assert_eq!(label.text(), "Widget class Widget");
        assert_eq!(label.filter_range, 0..6);
        assert!(!label.runs.is_empty());

        let filtered = lsp::CompletionItem {
            filter_text: Some("Wid".to_string()),
            ..class.clone()
        };
        let label = completion_label(&filtered, &language).expect("label");
        assert_eq!(label.filter_range, 0..3);

        for kind in [None, Some(CompletionItemKind::KEYWORD)] {
            let item = lsp::CompletionItem {
                kind,
                ..class.clone()
            };
            assert!(completion_label(&item, &language).is_none(), "{kind:?}");
        }
    }
}
