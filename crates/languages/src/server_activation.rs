use std::path::{Path, PathBuf};

use ::server_activation::{ProjectFit, ServerActivationRule, ServerProjectFit};
use async_trait::async_trait;
use language::{LanguageRegistry, LanguageServerName};
use project::Fs;

struct ServerActivation {
    server: &'static str,
    workspace_files: &'static [&'static str],
    package_dependencies: &'static [&'static str],
    manifest_fields: &'static [&'static str],
}

const JAVA_PROJECT_MARKERS: &[&str] = &[
    "**/{pom.xml,build.gradle,build.gradle.kts,settings.gradle,settings.gradle.kts,.project,.classpath}",
];

const GRADLE_PROJECT_MARKERS: &[&str] =
    &["**/{build.gradle,build.gradle.kts,settings.gradle,settings.gradle.kts}"];

// Only the project root counts. The probe also walks ignored directories, where `.venv` packages
// and `node_modules/node-gyp` carry their own `setup.py` and `pyproject.toml`, and a `*` here
// matches across `/`, so a pattern reaching into subdirectories cannot leave those out.
const PYTHON_PROJECT_MARKERS: &[&str] = &[
    "{pyproject.toml,setup.py,setup.cfg,Pipfile,uv.lock,poetry.lock,.python-version}",
    "requirements*.txt",
];

const SERVER_ACTIVATIONS: &[ServerActivation] = &[
    ServerActivation {
        server: "basedpyright",
        workspace_files: PYTHON_PROJECT_MARKERS,
        package_dependencies: &[],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "biome",
        workspace_files: &[
            "**/biome.json",
            "**/biome.jsonc",
            "**/.biome.json",
            "**/.biome.jsonc",
        ],
        package_dependencies: &["@biomejs/biome"],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "eslint",
        workspace_files: &["**/eslint.config.{js,cjs,mjs,ts,cts,mts}", "**/.eslintrc*"],
        // ESLint lints nothing without a configuration, so depending on it is not enough.
        package_dependencies: &[],
        manifest_fields: &["eslintConfig"],
    },
    ServerActivation {
        server: "oxlint",
        workspace_files: &[
            "**/.oxlintrc.json",
            "**/.oxlintrc.jsonc",
            // oxlint finds only these configurations on its own; a `.js` one needs `configPath`.
            "**/oxlint.config.{ts,mts}",
        ],
        package_dependencies: &["oxlint"],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "roslyn",
        workspace_files: &["**/*.{sln,slnx,csproj}"],
        package_dependencies: &[],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "jdtls",
        workspace_files: JAVA_PROJECT_MARKERS,
        package_dependencies: &[],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "gradle-language-server",
        workspace_files: GRADLE_PROJECT_MARKERS,
        package_dependencies: &[],
        manifest_fields: &[],
    },
    ServerActivation {
        server: "marksman",
        workspace_files: &[
            "**/.marksman.toml",
            "**/.obsidian",
            "**/mkdocs.yml",
            "**/mkdocs.yaml",
            "**/book.toml",
        ],
        package_dependencies: &[],
        manifest_fields: &[],
    },
];

pub(crate) fn register(languages: &LanguageRegistry) {
    for activation in SERVER_ACTIVATIONS {
        languages.register_server_activation(
            LanguageServerName::new_static(activation.server),
            rule(activation),
        );
    }
}

fn rule(activation: &ServerActivation) -> ServerActivationRule {
    ServerActivationRule::new(activation.workspace_files, activation.package_dependencies)
        .with_manifest_fields(activation.manifest_fields)
}

/// Starts a linter only in folders whose project installs it, as Node resolves packages from
/// the folder up: the server lints with the project's own copy, so without one it would only
/// hold memory and report that it cannot lint.
pub(crate) struct InstalledToolFit {
    package: &'static str,
    sharing: ServerSharing,
}

/// Which folders of a window one server may serve.
#[derive(Clone, Copy)]
pub(crate) enum ServerSharing {
    /// Folders that install the same version, for a server that is the project's own binary.
    SameVersion,
    /// Every folder runs its own server.
    Never,
}

impl InstalledToolFit {
    pub(crate) fn new(package: &'static str, sharing: ServerSharing) -> Self {
        Self { package, sharing }
    }
}

#[async_trait]
impl ServerProjectFit for InstalledToolFit {
    async fn probe(&self, worktree_root: &Path, _: &[PathBuf], fs: &dyn Fs) -> ProjectFit {
        match ::server_activation::find_installed_package(fs, worktree_root, self.package).await {
            Some(installed) => ProjectFit {
                serves: true,
                installation: Some(match self.sharing {
                    ServerSharing::SameVersion => installed.installation(),
                    ServerSharing::Never => format!(
                        "{} for {}",
                        installed.installation(),
                        worktree_root.display()
                    )
                    .into(),
                }),
            },
            None => ProjectFit {
                serves: false,
                installation: None,
            },
        }
    }
}

#[cfg(test)]
mod server_activation_tests;
