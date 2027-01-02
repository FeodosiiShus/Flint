#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines,
    clippy::unwrap_used
)]

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use fs::{Fs, linked_worktree_for_path};
use globset::{Glob, GlobSet, GlobSetBuilder};
use gpui::SharedString;
use util::rel_path::RelPath;

const PACKAGE_MANIFEST_NAME: &str = "package.json";

const DEPENDENCY_SECTIONS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

#[derive(Clone, Debug)]
pub struct ServerActivationRule {
    workspace_files: GlobSet,
    package_dependencies: Vec<String>,
    manifest_fields: Vec<String>,
}

impl ServerActivationRule {
    pub fn new(workspace_files: &[&str], package_dependencies: &[&str]) -> Self {
        let mut builder = GlobSetBuilder::new();
        for pattern in workspace_files {
            match Glob::new(pattern) {
                Ok(glob) => {
                    builder.add(glob);
                }
                Err(error) => log::warn!("invalid server activation pattern {pattern:?}: {error}"),
            }
        }
        let workspace_files = match builder.build() {
            Ok(workspace_files) => workspace_files,
            Err(error) => {
                log::warn!("failed to build server activation patterns: {error}");
                GlobSet::empty()
            }
        };

        Self {
            workspace_files,
            package_dependencies: package_dependencies
                .iter()
                .map(|name| name.to_string())
                .collect(),
            manifest_fields: Vec::new(),
        }
    }

    /// Also activates the server for a `package.json` with one of these top-level fields, where
    /// a tool keeps its configuration, like ESLint's legacy `eslintConfig`.
    pub fn with_manifest_fields(mut self, fields: &[&str]) -> Self {
        self.manifest_fields = fields.iter().map(|field| field.to_string()).collect();
        self
    }

    pub fn has_workspace_files(&self) -> bool {
        !self.workspace_files.is_empty()
    }

    pub fn matches_workspace_file(&self, relative_path: &str) -> bool {
        self.workspace_files.is_match(relative_path)
    }

    pub fn has_package_dependencies(&self) -> bool {
        !self.package_dependencies.is_empty()
    }

    /// Whether a `package.json` can activate the server.
    pub fn reads_manifests(&self) -> bool {
        !self.package_dependencies.is_empty() || !self.manifest_fields.is_empty()
    }

    pub fn is_dependency(&self, name: &str) -> bool {
        self.package_dependencies
            .iter()
            .any(|pattern| match pattern.strip_suffix('*') {
                Some(prefix) => name.starts_with(prefix),
                None => pattern == name,
            })
    }

    pub fn manifest_declares_dependency(&self, manifest: &str) -> Option<bool> {
        let serde_json::Value::Object(manifest) =
            serde_json::from_str::<serde_json::Value>(manifest).ok()?
        else {
            return None;
        };

        Some(
            DEPENDENCY_SECTIONS
                .iter()
                .filter_map(|section| manifest.get(*section)?.as_object())
                .flat_map(|section| section.keys())
                .any(|name| self.is_dependency(name)),
        )
    }

    /// Whether the `package.json` activates the server, `None` when it is not a JSON object.
    pub fn manifest_activates(&self, manifest: &str) -> Option<bool> {
        let serde_json::Value::Object(fields) =
            serde_json::from_str::<serde_json::Value>(manifest).ok()?
        else {
            return None;
        };
        if self
            .manifest_fields
            .iter()
            .any(|field| fields.contains_key(field))
        {
            return Some(true);
        }
        self.manifest_declares_dependency(manifest)
    }
}

/// What a server's project fit finds for one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectFit {
    pub serves: bool,
    /// The project's own installation the server runs; folders share a server only when they
    /// have the same one. `None` when the server runs the copy Flint provides.
    pub installation: Option<SharedString>,
}

/// Decides from a project's own setup whether a server serves it: a linter the project does not
/// install cannot lint it, and the TypeScript server has to match the TypeScript the project
/// builds with.
#[async_trait]
pub trait ServerProjectFit: Send + Sync {
    /// Whether the probe reads this worktree file, so that a change to it can change the answer.
    /// Changes to `package.json` and lockfiles always probe again.
    fn reads(&self, _path: &RelPath) -> bool {
        false
    }

    /// `worktree_files` are the absolute paths of the worktree files `reads` accepts.
    async fn probe(
        &self,
        worktree_root: &Path,
        worktree_files: &[PathBuf],
        fs: &dyn Fs,
    ) -> ProjectFit;
}

/// A package installed in `node_modules`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPackage {
    pub name: String,
    pub directory: PathBuf,
    pub version: Option<String>,
}

impl InstalledPackage {
    /// Tells installations apart: `name@version`, or the directory when it has no version.
    pub fn installation(&self) -> SharedString {
        match &self.version {
            Some(version) => format!("{}@{version}", self.name).into(),
            None => self.directory.to_string_lossy().into_owned().into(),
        }
    }

    pub fn major_version(&self) -> Option<u64> {
        let version = self.version.as_deref()?;
        semver::Version::parse(version)
            .ok()
            .map(|version| version.major)
    }
}

/// The package in `directory/node_modules`, if it is installed there.
pub async fn installed_package_in(
    fs: &dyn Fs,
    directory: &Path,
    name: &str,
) -> Option<InstalledPackage> {
    let package_directory = directory.join("node_modules").join(name);
    let manifest = fs
        .load(&package_directory.join(PACKAGE_MANIFEST_NAME))
        .await
        .ok()?;
    let version = serde_json::from_str::<serde_json::Value>(&manifest)
        .ok()
        .and_then(|manifest| Some(manifest.get("version")?.as_str()?.to_owned()));
    Some(InstalledPackage {
        name: name.to_owned(),
        directory: package_directory,
        version,
    })
}

pub async fn package_resolution_directories(fs: &dyn Fs, worktree_root: &Path) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = worktree_root.ancestors().map(Path::to_path_buf).collect();
    if let Some(linked_worktree) = linked_worktree_for_path(fs, worktree_root).await {
        for ancestor in linked_worktree.main_repository_root.ancestors() {
            if !directories
                .iter()
                .any(|directory| directory.as_path() == ancestor)
            {
                directories.push(ancestor.to_path_buf());
            }
        }
    }
    directories
}

/// The package as Node resolves it from `directory`: from the `node_modules` of the directory or
/// of the nearest ancestor that has it, which covers a package of a monorepo opened on its own.
pub async fn find_installed_package(
    fs: &dyn Fs,
    directory: &Path,
    name: &str,
) -> Option<InstalledPackage> {
    for directory in package_resolution_directories(fs, directory).await {
        if let Some(package) = installed_package_in(fs, &directory, name).await {
            return Some(package);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, directory: &str, version: Option<&str>) -> InstalledPackage {
        InstalledPackage {
            name: name.to_string(),
            directory: PathBuf::from(directory),
            version: version.map(str::to_string),
        }
    }

    #[test]
    fn new_rule_without_patterns_has_no_workspace_files() {
        let rule = ServerActivationRule::new(&[], &[]);
        assert!(!rule.has_workspace_files());
        assert!(!rule.matches_workspace_file("biome.json"));
    }

    #[test]
    fn new_rule_with_patterns_reports_workspace_files() {
        let rule = ServerActivationRule::new(&["**/biome.json"], &[]);
        assert!(rule.has_workspace_files());
    }

    #[test]
    fn invalid_patterns_are_ignored_and_leave_rule_non_matching() {
        let rule = ServerActivationRule::new(&["[", "{"], &[]);
        assert!(!rule.has_workspace_files());
        assert!(!rule.matches_workspace_file("["));
        assert!(!rule.matches_workspace_file("{"));
    }

    #[test]
    fn invalid_pattern_does_not_disable_valid_patterns() {
        let rule = ServerActivationRule::new(&["[", "**/biome.jsonc"], &[]);
        assert!(rule.has_workspace_files());
        assert!(rule.matches_workspace_file("packages/web/biome.jsonc"));
        assert!(!rule.matches_workspace_file("["));
    }

    #[test]
    fn glob_matches_root_and_nested_configuration_files() {
        let rule = ServerActivationRule::new(&["**/eslint.config.{js,mjs,ts}"], &[]);
        for path in [
            "eslint.config.js",
            "packages/web/eslint.config.mjs",
            "a/b/c/eslint.config.ts",
        ] {
            assert!(rule.matches_workspace_file(path), "{path}");
        }
        for path in [
            "eslint.config.json",
            "src/eslint.config.json",
            "eslint.config.mjs.bak",
        ] {
            assert!(!rule.matches_workspace_file(path), "{path}");
        }
    }

    #[test]
    fn glob_star_suffix_patterns_match_configurations() {
        let rule = ServerActivationRule::new(&["**/.eslintrc*"], &[]);
        assert!(rule.matches_workspace_file(".eslintrc"));
        assert!(rule.matches_workspace_file("packages/ui/.eslintrc.yml"));
        assert!(!rule.matches_workspace_file("src/eslintrc"));
    }

    #[test]
    fn rule_without_package_dependencies_reports_empty_dependencies() {
        let rule = ServerActivationRule::new(&["**/biome.json"], &[]);
        assert!(!rule.has_package_dependencies());
        assert!(!rule.reads_manifests());
    }

    #[test]
    fn manifest_fields_alone_make_the_rule_read_manifests() {
        let rule = ServerActivationRule::new(&[], &[]).with_manifest_fields(&["eslintConfig"]);
        assert!(rule.reads_manifests());
        assert!(!rule.has_package_dependencies());
    }

    #[test]
    fn dependencies_alone_make_the_rule_read_manifests() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert!(rule.reads_manifests());
        assert!(rule.has_package_dependencies());
    }

    #[test]
    fn is_dependency_matches_exact_package_name() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert!(rule.is_dependency("eslint"));
        assert!(!rule.is_dependency("eslint-plugin-react"));
        assert!(!rule.is_dependency("typescript-eslint"));
        assert!(!rule.is_dependency("ESLint"));
    }

    #[test]
    fn is_dependency_matches_star_suffix_as_prefix() {
        let rule = ServerActivationRule::new(&[], &["@typescript-eslint/*"]);
        assert!(rule.is_dependency("@typescript-eslint/parser"));
        assert!(rule.is_dependency("@typescript-eslint/eslint-plugin"));
        assert!(rule.is_dependency("@typescript-eslint/"));
        assert!(!rule.is_dependency("@typescript-eslint"));
        assert!(!rule.is_dependency("typescript-eslint/parser"));
    }

    #[test]
    fn is_dependency_star_matches_every_name() {
        let rule = ServerActivationRule::new(&[], &["*"]);
        assert!(rule.is_dependency(""));
        assert!(rule.is_dependency("anything"));
    }

    #[test]
    fn is_dependency_multiple_patterns_any_match_wins() {
        let rule = ServerActivationRule::new(&[], &["oxlint", "@biomejs/*"]);
        assert!(rule.is_dependency("oxlint"));
        assert!(rule.is_dependency("@biomejs/biome"));
        assert!(!rule.is_dependency("biome"));
    }

    #[test]
    fn manifest_declares_dependency_returns_none_for_invalid_json() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(rule.manifest_declares_dependency("not json"), None);
        assert_eq!(rule.manifest_declares_dependency(""), None);
        assert_eq!(rule.manifest_declares_dependency("{"), None);
    }

    #[test]
    fn manifest_declares_dependency_returns_none_for_non_object_json() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(rule.manifest_declares_dependency("[]"), None);
        assert_eq!(rule.manifest_declares_dependency("\"eslint\""), None);
        assert_eq!(rule.manifest_declares_dependency("null"), None);
        assert_eq!(rule.manifest_declares_dependency("42"), None);
    }

    #[test]
    fn manifest_declares_dependency_returns_false_without_matching_sections() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(rule.manifest_declares_dependency("{}"), Some(false));
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"name":"app","version":"1.0.0"}"#),
            Some(false)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"dependencies":{"not-eslint":"1"}}"#),
            Some(false)
        );
    }

    #[test]
    fn manifest_declares_dependency_checks_all_four_dependency_sections() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        for manifest in [
            r#"{"dependencies":{"eslint":"9.0.0"}}"#,
            r#"{"devDependencies":{"eslint":"9.0.0"}}"#,
            r#"{"peerDependencies":{"eslint":"9.0.0"}}"#,
            r#"{"optionalDependencies":{"eslint":"9.0.0"}}"#,
        ] {
            assert_eq!(
                rule.manifest_declares_dependency(manifest),
                Some(true),
                "{manifest}"
            );
        }
    }

    #[test]
    fn manifest_declares_dependency_ignores_nested_dependency_objects() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        let manifest = r#"{
            "dependencies": {"wrapper": {"dependencies": {"eslint": "9"}}},
            "scripts": {"eslint": "eslint ."}
        }"#;
        assert_eq!(rule.manifest_declares_dependency(manifest), Some(false));
    }

    #[test]
    fn manifest_declares_dependency_ignores_non_object_dependency_section() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"dependencies":["eslint"]}"#),
            Some(false)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"devDependencies":null}"#),
            Some(false)
        );
    }

    #[test]
    fn manifest_declares_dependency_counts_any_value_type() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"dependencies":{"eslint":null}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"dependencies":{"eslint":123}}"#),
            Some(true)
        );
    }

    #[test]
    fn manifest_declares_dependency_uses_wildcard_patterns() {
        let rule = ServerActivationRule::new(&[], &["@typescript-eslint/*"]);
        assert_eq!(
            rule.manifest_declares_dependency(
                r#"{"devDependencies":{"@typescript-eslint/parser":"8"}}"#
            ),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"devDependencies":{"@typescript-eslint":"8"}}"#),
            Some(false)
        );
    }

    #[test]
    fn manifest_activates_returns_none_for_invalid_json() {
        let rule = ServerActivationRule::new(&[], &["eslint"]);
        assert_eq!(rule.manifest_activates("nope"), None);
        assert_eq!(rule.manifest_activates("[]"), None);
        assert_eq!(rule.manifest_activates("true"), None);
    }

    #[test]
    fn manifest_activates_by_manifest_field() {
        let rule = ServerActivationRule::new(&[], &[]).with_manifest_fields(&["eslintConfig"]);
        assert_eq!(
            rule.manifest_activates(r#"{"eslintConfig":{"root":true}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"eslintConfig":null}"#),
            Some(true)
        );
        assert_eq!(rule.manifest_activates(r#"{"name":"app"}"#), Some(false));
    }

    #[test]
    fn manifest_activates_matches_any_configured_manifest_field() {
        let rule =
            ServerActivationRule::new(&[], &[]).with_manifest_fields(&["prettier", "eslintConfig"]);
        assert_eq!(rule.manifest_activates(r#"{"prettier":{}}"#), Some(true));
        assert_eq!(
            rule.manifest_activates(r#"{"eslintConfig":{}}"#),
            Some(true)
        );
        assert_eq!(rule.manifest_activates(r#"{"biome":{}}"#), Some(false));
    }

    #[test]
    fn manifest_fields_are_replaced_not_accumulated() {
        let rule = ServerActivationRule::new(&[], &[])
            .with_manifest_fields(&["first"])
            .with_manifest_fields(&["second"]);
        assert_eq!(rule.manifest_activates(r#"{"first":1}"#), Some(false));
        assert_eq!(rule.manifest_activates(r#"{"second":1}"#), Some(true));
    }

    #[test]
    fn with_empty_manifest_fields_clears_previous_fields() {
        let rule = ServerActivationRule::new(&[], &[])
            .with_manifest_fields(&["first"])
            .with_manifest_fields(&[]);
        assert_eq!(rule.manifest_activates(r#"{"first":1}"#), Some(false));
        assert!(!rule.reads_manifests());
    }

    #[test]
    fn manifest_activates_by_declared_dependency_when_no_field_matches() {
        let rule = ServerActivationRule::new(&[], &["oxlint"]).with_manifest_fields(&["oxc"]);
        assert_eq!(
            rule.manifest_activates(r#"{"devDependencies":{"oxlint":"1"}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"devDependencies":{"eslint":"9"}}"#),
            Some(false)
        );
    }

    #[test]
    fn manifest_field_wins_even_when_dependency_is_absent() {
        let rule =
            ServerActivationRule::new(&[], &["oxlint"]).with_manifest_fields(&["oxc_config"]);
        assert_eq!(
            rule.manifest_activates(r#"{"oxc_config":false,"devDependencies":{}}"#),
            Some(true)
        );
    }

    #[test]
    fn manifest_activates_without_dependencies_or_fields_is_false() {
        let rule = ServerActivationRule::new(&["**/config.json"], &[]);
        assert!(!rule.reads_manifests());
        assert_eq!(
            rule.manifest_activates(r#"{"config.json":true}"#),
            Some(false)
        );
    }

    #[test]
    fn installed_package_installation_includes_version() {
        let package = package("oxlint", "/repo/node_modules/oxlint", Some("1.20.0"));
        assert_eq!(package.installation(), "oxlint@1.20.0");
    }

    #[test]
    fn installed_package_installation_falls_back_to_directory() {
        let package = package("oxlint", "/repo/node_modules/oxlint", None);
        assert_eq!(package.installation(), "/repo/node_modules/oxlint");
    }

    #[test]
    fn installed_package_major_version_parses_semver() {
        assert_eq!(
            package("typescript", "/repo/ts", Some("5.9.3")).major_version(),
            Some(5)
        );
        assert_eq!(
            package("typescript", "/repo/ts", Some("7.0.0")).major_version(),
            Some(7)
        );
        assert_eq!(
            package("typescript", "/repo/ts", Some("6.0.0-beta.1")).major_version(),
            Some(6)
        );
    }

    #[test]
    fn installed_package_major_version_rejects_invalid_or_missing_versions() {
        assert_eq!(
            package("typescript", "/repo/ts", None).major_version(),
            None
        );
        assert_eq!(
            package("typescript", "/repo/ts", Some("not-a-version")).major_version(),
            None
        );
        assert_eq!(
            package("typescript", "/repo/ts", Some("v1.2.3")).major_version(),
            None
        );
        assert_eq!(
            package("typescript", "/repo/ts", Some("")).major_version(),
            None
        );
    }

    struct DefaultReadsFit;

    #[async_trait]
    impl ServerProjectFit for DefaultReadsFit {
        async fn probe(&self, _: &Path, _: &[PathBuf], _: &dyn Fs) -> ProjectFit {
            ProjectFit {
                serves: true,
                installation: None,
            }
        }
    }

    #[test]
    fn default_project_fit_does_not_claim_to_read_any_file() {
        let fit = DefaultReadsFit;
        let tsconfig = RelPath::from_unix_str("tsconfig.json").unwrap();
        let package_json = RelPath::from_unix_str("package.json").unwrap();
        assert!(!fit.reads(tsconfig));
        assert!(!fit.reads(package_json));
    }
}
