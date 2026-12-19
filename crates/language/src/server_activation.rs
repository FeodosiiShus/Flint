use std::path::{Path, PathBuf};

use async_trait::async_trait;
use fs::Fs;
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

/// The package as Node resolves it from `directory`: from the `node_modules` of the directory or
/// of the nearest ancestor that has it, which covers a package of a monorepo opened on its own.
pub async fn find_installed_package(
    fs: &dyn Fs,
    directory: &Path,
    name: &str,
) -> Option<InstalledPackage> {
    for directory in directory.ancestors() {
        if let Some(package) = installed_package_in(fs, directory, name).await {
            return Some(package);
        }
    }
    None
}
