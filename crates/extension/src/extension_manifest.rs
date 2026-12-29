use std::borrow::Cow;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, anyhow, bail};
use cloud_api_types::ExtensionProvides;
use collections::{BTreeMap, BTreeSet, HashMap};
use fs::Fs;
use language::LanguageName;
use lsp::LanguageServerName;
use semver::Version;
use serde::{Deserialize, Serialize};
use util::paths::PathStyle;
use util::rel_path::{RelPath, RelPathBuf};

use crate::ExtensionCapability;

/// This is the old version of the extension manifest, from when it was `extension.json`.
#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
pub struct OldExtensionManifest {
    pub name: String,
    pub version: Arc<str>,

    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,

    #[serde(default)]
    pub themes: BTreeMap<Arc<str>, RelPathBuf>,
    #[serde(default)]
    pub languages: BTreeMap<Arc<str>, RelPathBuf>,
    #[serde(default)]
    pub grammars: BTreeMap<Arc<str>, RelPathBuf>,
}

/// The schema version of the [`ExtensionManifest`].
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy, Serialize, Deserialize)]
pub struct SchemaVersion(pub i32);

impl fmt::Display for SchemaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl SchemaVersion {
    pub const ZERO: Self = Self(0);
    /// The latest schema version supported by Zed.
    pub const CURRENT: Self = Self(1);

    pub fn is_v0(&self) -> bool {
        self == &Self::ZERO
    }
}

// TODO: We should change this to just always be a Vec<PathBuf> once we bump the
// extension.toml schema version to 2
#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExtensionSnippets {
    Single(PathBuf),
    Multiple(Vec<PathBuf>),
}

impl ExtensionSnippets {
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        match self {
            ExtensionSnippets::Single(path) => std::slice::from_ref(path).iter(),
            ExtensionSnippets::Multiple(paths) => paths.iter(),
        }
    }
}

impl From<&str> for ExtensionSnippets {
    fn from(value: &str) -> Self {
        ExtensionSnippets::Single(value.into())
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: Arc<str>,
    pub name: String,
    pub version: Arc<str>,
    pub schema_version: SchemaVersion,

    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub lib: LibManifestEntry,

    #[serde(default)]
    pub themes: Vec<RelPathBuf>,
    #[serde(default)]
    pub icon_themes: Vec<RelPathBuf>,
    #[serde(default)]
    pub languages: Vec<RelPathBuf>,
    #[serde(default)]
    pub grammars: BTreeMap<Arc<str>, GrammarManifestEntry>,
    #[serde(default)]
    pub language_servers: BTreeMap<LanguageServerName, LanguageServerManifestEntry>,
    #[serde(default)]
    pub snippets: Option<ExtensionSnippets>,
    #[serde(default)]
    pub capabilities: Vec<ExtensionCapability>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub debug_adapters: BTreeMap<Arc<str>, DebugAdapterManifestEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub debug_locators: BTreeMap<Arc<str>, DebugLocatorManifestEntry>,
}

impl ExtensionManifest {
    /// Returns the set of features provided by the extension.
    pub fn provides(&self) -> BTreeSet<ExtensionProvides> {
        let mut provides = BTreeSet::default();
        if !self.themes.is_empty() {
            provides.insert(ExtensionProvides::Themes);
        }

        if !self.icon_themes.is_empty() {
            provides.insert(ExtensionProvides::IconThemes);
        }

        if !self.languages.is_empty() {
            provides.insert(ExtensionProvides::Languages);
        }

        if !self.grammars.is_empty() {
            provides.insert(ExtensionProvides::Grammars);
        }

        if !self.language_servers.is_empty() {
            provides.insert(ExtensionProvides::LanguageServers);
        }

        if self.snippets.is_some() {
            provides.insert(ExtensionProvides::Snippets);
        }

        if !self.debug_adapters.is_empty() {
            provides.insert(ExtensionProvides::DebugAdapters);
        }

        provides
    }

    pub fn allow_exec(
        &self,
        desired_command: &str,
        desired_args: &[impl AsRef<str> + std::fmt::Debug],
    ) -> Result<()> {
        let is_allowed = self.capabilities.iter().any(|capability| match capability {
            ExtensionCapability::ProcessExec(capability) => {
                capability.allows(desired_command, desired_args)
            }
            _ => false,
        });

        if !is_allowed {
            bail!(
                "capability for process:exec {desired_command} {desired_args:?} was not listed in the extension manifest",
            );
        }

        Ok(())
    }

    pub fn allow_remote_load(&self) -> bool {
        self.remote_load().is_some()
    }

    pub fn remote_load(&self) -> Option<RemoteLoad<'_>> {
        (!self.language_servers.is_empty()
            || !self.debug_adapters.is_empty()
            || !self.debug_locators.is_empty())
        .then_some(RemoteLoad { manifest: self })
    }
}

pub struct RemoteLoad<'a> {
    manifest: &'a ExtensionManifest,
}

impl RemoteLoad<'_> {
    pub fn language_dependencies(&self) -> impl Iterator<Item = LanguageName> + '_ {
        self.manifest
            .language_servers
            .values()
            .flat_map(|language_server_config| language_server_config.languages())
    }
}

pub fn build_debug_adapter_schema_path(
    adapter_name: &Arc<str>,
    meta: &DebugAdapterManifestEntry,
) -> anyhow::Result<RelPathBuf> {
    match &meta.schema_path {
        Some(path) => Ok(path.clone()),
        None => RelPath::new(
            &Path::new("debug_adapter_schemas")
                .join(Path::new(adapter_name.as_ref()).with_extension("json")),
            PathStyle::local(),
        )
        .map(Cow::into_owned),
    }
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub struct LibManifestEntry {
    pub kind: Option<ExtensionLibraryKind>,
    pub version: Option<Version>,
}

#[derive(Clone, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub enum ExtensionLibraryKind {
    Rust,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub struct GrammarManifestEntry {
    pub repository: String,
    #[serde(alias = "commit")]
    pub rev: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub struct LanguageServerManifestEntry {
    /// Deprecated in favor of `languages`.
    #[serde(default)]
    language: Option<LanguageName>,
    /// The list of languages this language server should work with.
    #[serde(default)]
    languages: Vec<LanguageName>,
    #[serde(default)]
    pub language_ids: HashMap<LanguageName, String>,
    #[serde(default)]
    pub code_action_kinds: Option<Vec<lsp::CodeActionKind>>,
    /// Languages (from `languages`) for which this language server is not started
    /// unless the user explicitly lists it in their `language_servers` setting.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    opt_in_languages: BTreeSet<LanguageName>,
}

impl LanguageServerManifestEntry {
    /// Returns the list of languages for the language server.
    ///
    /// Prefer this over accessing the `language` or `languages` fields directly,
    /// as we currently support both.
    ///
    /// We can replace this with just field access for the `languages` field once
    /// we have removed `language`.
    pub fn languages(&self) -> impl IntoIterator<Item = LanguageName> + '_ {
        let language = if self.languages.is_empty() {
            self.language.clone()
        } else {
            None
        };
        self.languages.iter().cloned().chain(language)
    }

    /// Returns the languages for which the language server is disabled by default.
    pub fn opt_in_languages(&self) -> &BTreeSet<LanguageName> {
        &self.opt_in_languages
    }

    /// Returns whether the language server should only be started for the given
    /// language when the user explicitly enables it.
    pub fn is_opt_in_for(&self, language: &LanguageName) -> bool {
        self.opt_in_languages.contains(language)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub struct DebugAdapterManifestEntry {
    pub schema_path: Option<RelPathBuf>,
}

#[derive(Clone, PartialEq, Eq, Debug, Deserialize, Serialize)]
pub struct DebugLocatorManifestEntry {}

impl ExtensionManifest {
    pub async fn load(fs: Arc<dyn Fs>, extension_dir: &Path) -> Result<Self> {
        let manifest = Self::parse(fs, extension_dir).await?;
        check_extension_id(&manifest.id)?;
        Ok(manifest)
    }

    async fn parse(fs: Arc<dyn Fs>, extension_dir: &Path) -> Result<Self> {
        let extension_name = extension_dir
            .file_name()
            .and_then(OsStr::to_str)
            .context("invalid extension name")?;

        let extension_manifest_path = extension_dir.join("extension.toml");
        if fs.is_file(&extension_manifest_path).await {
            let manifest_content = fs.load(&extension_manifest_path).await.with_context(|| {
                format!("loading {extension_name} extension.toml, {extension_manifest_path:?}")
            })?;
            toml::from_str(&manifest_content).map_err(|err| {
                anyhow!("Invalid extension.toml for extension {extension_name}:\n{err}")
            })
        } else if let extension_manifest_path = extension_manifest_path.with_extension("json")
            && fs.is_file(&extension_manifest_path).await
        {
            let manifest_content = fs.load(&extension_manifest_path).await.with_context(|| {
                format!("loading {extension_name} extension.json, {extension_manifest_path:?}")
            })?;

            serde_json::from_str::<OldExtensionManifest>(&manifest_content)
                .with_context(|| format!("invalid extension.json for extension {extension_name}"))
                .map(|manifest_json| manifest_from_old_manifest(manifest_json, extension_name))
        } else {
            anyhow::bail!("No extension manifest found for extension {extension_name}")
        }
    }
}

/// An extension id names the extension's work directory and its cache files, so it must be a
/// single plain path component: `..` would leave the extensions directory, and a dot name such as
/// `.compiled-components` could reach files the host trusts.
pub fn check_extension_id(id: &str) -> Result<()> {
    anyhow::ensure!(
        !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', '\0']),
        "invalid extension id {id:?}: it must be a plain name without path separators or a leading dot"
    );
    Ok(())
}

fn manifest_from_old_manifest(
    manifest_json: OldExtensionManifest,
    extension_id: &str,
) -> ExtensionManifest {
    ExtensionManifest {
        id: extension_id.into(),
        name: manifest_json.name,
        version: manifest_json.version,
        description: manifest_json.description,
        repository: manifest_json.repository,
        authors: manifest_json.authors,
        schema_version: SchemaVersion::ZERO,
        lib: Default::default(),
        themes: {
            let mut themes = manifest_json.themes.into_values().collect::<Vec<_>>();
            themes.sort_unstable();
            themes.dedup();
            themes
        },
        icon_themes: Vec::new(),
        languages: {
            let mut languages = manifest_json.languages.into_values().collect::<Vec<_>>();
            languages.sort_unstable();
            languages.dedup();
            languages
        },
        grammars: manifest_json
            .grammars
            .into_keys()
            .map(|grammar_name| (grammar_name, Default::default()))
            .collect(),
        language_servers: Default::default(),
        snippets: None,
        capabilities: Vec::new(),
        debug_adapters: Default::default(),
        debug_locators: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use util::rel_path::rel_path_buf;

    use crate::ProcessExecCapability;

    use super::*;

    #[test]
    fn extension_ids_must_be_plain_names() {
        for id in ["html", "my-extension_2", "C", "my.extension"] {
            assert!(check_extension_id(id).is_ok(), "{id:?} should be accepted");
        }
        for id in [
            "",
            ".",
            "..",
            ".compiled-components",
            "a/b",
            "a\\b",
            "../escape",
            "a\0b",
        ] {
            assert!(check_extension_id(id).is_err(), "{id:?} should be rejected");
        }
    }

    fn extension_manifest() -> ExtensionManifest {
        ExtensionManifest {
            id: "test".into(),
            name: "Test".to_string(),
            version: "1.0.0".into(),
            schema_version: SchemaVersion::ZERO,
            description: None,
            repository: None,
            authors: vec![],
            lib: Default::default(),
            themes: vec![],
            icon_themes: vec![],
            languages: vec![],
            grammars: BTreeMap::default(),
            language_servers: BTreeMap::default(),
            snippets: None,
            capabilities: vec![],
            debug_adapters: Default::default(),
            debug_locators: Default::default(),
        }
    }

    #[test]
    fn test_build_adapter_schema_path_with_schema_path() {
        let adapter_name = Arc::from("my_adapter");
        let entry = DebugAdapterManifestEntry {
            schema_path: Some(rel_path_buf("foo/bar")),
        };

        let path = build_debug_adapter_schema_path(&adapter_name, &entry).unwrap();
        assert_eq!(path, rel_path_buf("foo/bar"));
    }

    #[test]
    fn test_build_adapter_schema_path_without_schema_path() {
        let adapter_name = Arc::from("my_adapter");
        let entry = DebugAdapterManifestEntry::default();

        let path = build_debug_adapter_schema_path(&adapter_name, &entry).unwrap();
        assert_eq!(path, rel_path_buf("debug_adapter_schemas/my_adapter.json"));
    }

    #[test]
    fn test_allow_exec_exact_match() {
        let manifest = ExtensionManifest {
            capabilities: vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: "ls".to_string(),
                args: vec!["-la".to_string()],
            })],
            ..extension_manifest()
        };

        assert!(manifest.allow_exec("ls", &["-la"]).is_ok());
        assert!(manifest.allow_exec("ls", &["-l"]).is_err());
        assert!(manifest.allow_exec("pwd", &[] as &[&str]).is_err());
    }

    #[test]
    fn test_allow_exec_wildcard_arg() {
        let manifest = ExtensionManifest {
            capabilities: vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: "git".to_string(),
                args: vec!["*".to_string()],
            })],
            ..extension_manifest()
        };

        assert!(manifest.allow_exec("git", &["status"]).is_ok());
        assert!(manifest.allow_exec("git", &["commit"]).is_ok());
        assert!(manifest.allow_exec("git", &["status", "-s"]).is_err()); // too many args
        assert!(manifest.allow_exec("npm", &["install"]).is_err()); // wrong command
    }

    #[test]
    fn test_allow_exec_double_wildcard() {
        let manifest = ExtensionManifest {
            capabilities: vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: "cargo".to_string(),
                args: vec!["test".to_string(), "**".to_string()],
            })],
            ..extension_manifest()
        };

        assert!(manifest.allow_exec("cargo", &["test"]).is_ok());
        assert!(manifest.allow_exec("cargo", &["test", "--all"]).is_ok());
        assert!(
            manifest
                .allow_exec("cargo", &["test", "--all", "--no-fail-fast"])
                .is_ok()
        );
        assert!(manifest.allow_exec("cargo", &["build"]).is_err()); // wrong first arg
    }

    #[test]
    fn test_allow_exec_mixed_wildcards() {
        let manifest = ExtensionManifest {
            capabilities: vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: "docker".to_string(),
                args: vec!["run".to_string(), "*".to_string(), "**".to_string()],
            })],
            ..extension_manifest()
        };

        assert!(manifest.allow_exec("docker", &["run", "nginx"]).is_ok());
        assert!(manifest.allow_exec("docker", &["run"]).is_err());
        assert!(
            manifest
                .allow_exec("docker", &["run", "ubuntu", "bash"])
                .is_ok()
        );
        assert!(
            manifest
                .allow_exec("docker", &["run", "alpine", "sh", "-c", "echo hello"])
                .is_ok()
        );
        assert!(manifest.allow_exec("docker", &["ps"]).is_err()); // wrong first arg
    }

    #[test]
    fn test_deserialize_opt_in_languages() {
        let manifest: ExtensionManifest = toml::from_str(indoc::indoc! {r#"
            id = "test-manifest"
            name = "Test Manifest"
            version = "0.0.1"
            schema_version = 1

            [language_servers.default-server]
            languages = ["Julia"]

            [language_servers.opt-in-server]
            languages = ["Julia", "Markdown"]
            opt_in_languages = ["Julia"]
        "#})
        .expect("manifest should parse");

        let julia = LanguageName::new("Julia");
        let markdown = LanguageName::new("Markdown");

        let default_server =
            &manifest.language_servers[&LanguageServerName::new_static("default-server")];
        assert!(default_server.opt_in_languages().is_empty());
        assert!(!default_server.is_opt_in_for(&julia));

        let opt_in_server =
            &manifest.language_servers[&LanguageServerName::new_static("opt-in-server")];
        assert_eq!(
            opt_in_server.languages().into_iter().collect::<Vec<_>>(),
            vec![julia.clone(), markdown.clone()]
        );
        assert!(opt_in_server.is_opt_in_for(&julia));
        assert!(!opt_in_server.is_opt_in_for(&markdown));
    }

    #[test]
    fn a_published_manifest_is_read_in_all_its_spellings() {
        let manifest: ExtensionManifest = toml::from_str(indoc::indoc! {r#"
            id = "full"
            name = "Full"
            version = "1.0.0"
            schema_version = 1
            authors = ["Alice"]
            snippets = ["a.json", "b.json"]
            themes = ["themes/dark.json"]
            icon_themes = ["icons/main.json"]
            a_field_of_a_later_version = true

            [lib]
            kind = "Rust"
            version = "1.2.3"

            [grammars.json]
            repository = "https://example.com/json"
            commit = "deadbeef"

            [language_servers.old]
            language = "JSON"

            [language_servers.new]
            language = "Ignored"
            languages = ["Rust", "TOML"]
            language_ids = { Rust = "rust" }
            code_action_kinds = ["quickfix"]
            opt_in_languages = ["TOML"]

            [debug_adapters.lldb]
            [debug_locators.llvm]

            [[capabilities]]
            kind = "process:exec"
            command = "git"
            args = ["*"]

            [[capabilities]]
            kind = "download_file"
            host = "example.com"
            path = ["files", "*"]

            [[capabilities]]
            kind = "npm:install"
            package = "react"
        "#})
        .expect("manifest should parse");

        assert_eq!(manifest.lib.kind, Some(ExtensionLibraryKind::Rust));
        assert_eq!(manifest.lib.version, Some(Version::new(1, 2, 3)));
        assert_eq!(manifest.grammars["json"].rev, "deadbeef");
        assert_eq!(manifest.capabilities.len(), 3);
        let server = &manifest.language_servers[&LanguageServerName::new_static("new")];
        assert_eq!(
            server.opt_in_languages(),
            &BTreeSet::from_iter([LanguageName::new("TOML")])
        );
        assert_eq!(
            manifest
                .snippets
                .as_ref()
                .map(|snippets| snippets.paths().cloned().collect::<Vec<_>>()),
            Some(vec![PathBuf::from("a.json"), PathBuf::from("b.json")])
        );
        let mut dependencies: Vec<_> = manifest
            .remote_load()
            .expect("a manifest with language servers is loaded remotely")
            .language_dependencies()
            .collect();
        dependencies.sort();
        assert_eq!(
            dependencies,
            ["JSON", "Rust", "TOML"].map(LanguageName::new)
        );
        assert_eq!(ExtensionSnippets::from("one.json").paths().count(), 1);
    }

    #[test]
    fn what_an_extension_provides_and_whether_it_runs_on_a_remote() {
        use ExtensionProvides::*;

        let cases = [
            ("", vec![], false),
            (r#"themes = ["t.json"]"#, vec![Themes], false),
            (r#"icon_themes = ["i.json"]"#, vec![IconThemes], false),
            (r#"languages = ["languages/rust"]"#, vec![Languages], false),
            (
                "[grammars.rust]\nrepository = \"r\"\nrev = \"1\"",
                vec![Grammars],
                false,
            ),
            ("[language_servers.ls]", vec![LanguageServers], true),
            (r#"snippets = "s.json""#, vec![Snippets], false),
            ("[debug_adapters.lldb]", vec![DebugAdapters], true),
            ("[debug_locators.llvm]", vec![], true),
        ];
        for (section, provides, remote) in cases {
            let manifest: ExtensionManifest = toml::from_str(&format!(
                "id = \"a\"\nname = \"A\"\nversion = \"1.0.0\"\nschema_version = 1\n{section}"
            ))
            .expect("manifest should parse");
            assert_eq!(
                manifest.provides(),
                BTreeSet::from_iter(provides),
                "{section}"
            );
            assert_eq!(manifest.allow_remote_load(), remote, "{section}");
        }
    }

    #[test]
    fn exec_is_allowed_by_any_process_capability_and_by_nothing_else() {
        let exec = |command: &str, argument: &str| {
            ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: command.to_string(),
                args: vec![argument.to_string()],
            })
        };
        let manifest = ExtensionManifest {
            capabilities: vec![exec("git", "status"), exec("npm", "install")],
            ..extension_manifest()
        };
        assert!(manifest.allow_exec("git", &["status"]).is_ok());
        assert!(manifest.allow_exec("npm", &["install"]).is_ok());
        let error = manifest
            .allow_exec("cargo", &["test"])
            .expect_err("cargo is not listed");
        assert!(error.to_string().contains("process:exec"), "{error}");

        let manifest = ExtensionManifest {
            capabilities: vec![ExtensionCapability::NpmInstallPackage(
                crate::NpmInstallPackageCapability {
                    package: "*".to_string(),
                },
            )],
            ..extension_manifest()
        };
        assert!(manifest.allow_exec("git", &["status"]).is_err());
    }

    async fn load(
        directory: &str,
        files: serde_json::Value,
        cx: &mut gpui::TestAppContext,
    ) -> Result<ExtensionManifest> {
        let fs = fs::FakeFs::new(cx.executor());
        fs.insert_tree(directory, files).await;
        ExtensionManifest::load(fs, Path::new(directory)).await
    }

    #[gpui::test]
    async fn a_legacy_manifest_takes_its_id_from_the_directory(cx: &mut gpui::TestAppContext) {
        let legacy = r#"{
            "name": "Legacy",
            "version": "0.1.0",
            "themes": {"z": "themes/z.json", "a": "themes/a.json", "b": "themes/a.json"},
            "languages": {"z": "languages/z", "a": "languages/a", "b": "languages/a"},
            "grammars": {"rust": "grammars/rust.wasm"}
        }"#;
        let manifest = load(
            "/my-legacy",
            serde_json::json!({ "extension.json": legacy }),
            cx,
        )
        .await
        .expect("legacy manifest should load");
        assert_eq!(manifest.id.as_ref(), "my-legacy");
        assert!(manifest.schema_version.is_v0());
        assert_eq!(manifest.schema_version.to_string(), "0");
        assert_eq!(
            manifest.themes,
            ["themes/a.json", "themes/z.json"].map(rel_path_buf)
        );
        assert_eq!(
            manifest.languages,
            ["languages/a", "languages/z"].map(rel_path_buf)
        );
        assert!(manifest.grammars.contains_key("rust"));
    }

    #[gpui::test]
    async fn the_toml_manifest_wins_over_the_legacy_one(cx: &mut gpui::TestAppContext) {
        let files = serde_json::json!({
            "extension.toml": "id = \"new\"\nname = \"Toml\"\nversion = \"2.0.0\"\nschema_version = 1",
            "extension.json": r#"{"name": "Json", "version": "1.0.0"}"#,
        });
        let manifest = load("/both", files, cx)
            .await
            .expect("manifest should load");
        assert_eq!(manifest.name, "Toml");
    }

    #[gpui::test]
    async fn an_unusable_extension_directory_is_reported(cx: &mut gpui::TestAppContext) {
        let escaping =
            "id = \"../escape\"\nname = \"Bad\"\nversion = \"1.0.0\"\nschema_version = 1";
        let cases = [
            ("/a", serde_json::json!({}), "No extension manifest found"),
            (
                "/b",
                serde_json::json!({ "extension.toml": "id = [not valid" }),
                "Invalid extension.toml",
            ),
            (
                "/c",
                serde_json::json!({ "extension.json": r#"{"name": "No version"}"# }),
                "invalid extension.json",
            ),
            (
                "/d",
                serde_json::json!({ "extension.toml": escaping }),
                "invalid extension id",
            ),
            ("/", serde_json::json!({}), "invalid extension name"),
        ];
        for (directory, files, reason) in cases {
            let error = load(directory, files, cx)
                .await
                .expect_err("loading should fail");
            assert!(error.to_string().contains(reason), "{directory}: {error}");
        }
    }
}

/// Requirements for the manifest format of the next schema version.
///
/// These are skipped while [`SchemaVersion::CURRENT`] is below
/// `NEXT_SCHEMA_VERSION` and fail once it is bumped, until the manifest
/// format has been migrated.
#[cfg(test)]
mod next_schema_version_tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const NEXT_SCHEMA_VERSION: SchemaVersion = SchemaVersion(2);

    fn is_next_schema_version_supported() -> bool {
        SchemaVersion::CURRENT >= NEXT_SCHEMA_VERSION
    }

    fn parse_manifest(language_server: &str) -> Result<ExtensionManifest, toml::de::Error> {
        toml::from_str(&format!(
            indoc::indoc! {r#"
                id = "test-manifest"
                name = "Test Manifest"
                version = "0.0.1"
                schema_version = {}

                [language_servers.my-server]
                {}
            "#},
            NEXT_SCHEMA_VERSION, language_server
        ))
    }

    #[test]
    fn test_language_server_languages_must_not_be_a_list() {
        if !is_next_schema_version_supported() {
            return;
        }

        assert!(
            parse_manifest(indoc::indoc! {r#"
                languages = ["Julia", "Markdown"]
                language_ids = { Julia = "julia" }
                opt_in_languages = ["Julia"]
            "#})
            .is_err(),
            "`languages`, `language_ids` and `opt_in_languages` must be folded \
            into a single `languages` map on schema version {NEXT_SCHEMA_VERSION}",
        );
    }

    #[test]
    fn test_language_server_languages_are_a_map() {
        if !is_next_schema_version_supported() {
            return;
        }

        let manifest = parse_manifest(indoc::indoc! {r#"
            [language_servers.my-server.languages]
            Julia = { language_id = "julia", enabled_by_default = false }
            Markdown = {}
        "#})
        .unwrap_or_else(|error| {
            panic!(
                "language server languages must be a map keyed by language name \
                on schema version {NEXT_SCHEMA_VERSION}: {error}"
            )
        });

        let julia = LanguageName::new("Julia");
        let markdown = LanguageName::new("Markdown");
        let entry = &manifest.language_servers[&LanguageServerName::new_static("my-server")];
        assert_eq!(
            entry.languages().into_iter().collect::<Vec<_>>(),
            vec![julia.clone(), markdown.clone()]
        );
        assert_eq!(
            entry.language_ids.get(&julia).map(String::as_str),
            Some("julia")
        );
        assert!(entry.is_opt_in_for(&julia));
        assert!(!entry.is_opt_in_for(&markdown));
    }
}
