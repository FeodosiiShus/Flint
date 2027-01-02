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
mod server_activation_tests {
    use super::*;
    use server_activation as language;

    fn rule_for(server: &str) -> ServerActivationRule {
        SERVER_ACTIVATIONS
            .iter()
            .find(|activation| activation.server == server)
            .map(rule)
            .expect("every asserted server has an activation rule")
    }

    fn matches(server: &str, path: &str) -> bool {
        rule_for(server).matches_workspace_file(path)
    }

    /// Like the project's probe, which checks every worktree entry, ignored ones and directories
    /// included.
    fn activates_for_worktree(server: &str, files: &[&str]) -> bool {
        let rule = rule_for(server);
        files.iter().any(|file| {
            file.match_indices('/')
                .map(|(separator, _)| &file[..separator])
                .chain([*file])
                .any(|entry| rule.matches_workspace_file(entry))
        })
    }

    #[gpui::test]
    async fn a_linter_serves_only_folders_whose_project_installs_it(cx: &mut gpui::TestAppContext) {
        let fs = ::fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/projects"),
            serde_json::json!({
                "monorepo": {
                    "node_modules": { "oxlint": { "package.json": r#"{ "version": "1.20.0" }"# } },
                    "packages": { "web": { ".oxlintrc.json": "{}" } },
                },
                "uninstalled": { ".oxlintrc.json": "{}" },
            }),
        )
        .await;
        let probe = |fit: InstalledToolFit, root: &'static str| {
            let fs = fs.clone();
            async move { fit.probe(Path::new(root), &[], fs.as_ref()).await }
        };
        assert_eq!(
            probe(
                InstalledToolFit::new("oxlint", ServerSharing::SameVersion),
                util::path!("/projects/monorepo/packages/web")
            )
            .await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("oxlint@1.20.0")),
            },
            "a package of a monorepo lints with the repository's oxlint"
        );
        assert_eq!(
            probe(
                InstalledToolFit::new("oxlint", ServerSharing::Never),
                util::path!("/projects/monorepo")
            )
            .await,
            ProjectFit {
                serves: true,
                installation: Some(
                    concat!("oxlint@1.20.0 for ", util::path!("/projects/monorepo")).into()
                ),
            },
            "a server that is never shared is tied to its folder"
        );
        assert_eq!(
            probe(
                InstalledToolFit::new("oxlint", ServerSharing::SameVersion),
                util::path!("/projects/uninstalled")
            )
            .await,
            ProjectFit {
                serves: false,
                installation: None,
            },
            "a configuration without the tool installed starts nothing"
        );
    }

    #[gpui::test]
    async fn a_linter_serves_linked_worktrees_using_repository_or_local_installations(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = ::fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/repo"),
            serde_json::json!({
                ".git": {
                    "worktrees": {
                        "feature": { "commondir": "../../", "HEAD": "ref: refs/heads/feature" },
                        "local": { "commondir": "../../", "HEAD": "ref: refs/heads/local" },
                    },
                },
                "node_modules": { "oxlint": { "package.json": r#"{ "version": "1.20.0" }"# } },
                "package.json": "{}",
            }),
        )
        .await;
        fs.insert_tree(
            util::path!("/worktrees/feature"),
            serde_json::json!({
                ".git": "gitdir: /repo/.git/worktrees/feature",
                "package.json": "{}",
                "packages": { "web": { "src": { "main.ts": "" } } },
            }),
        )
        .await;
        fs.insert_tree(
            util::path!("/worktrees/local"),
            serde_json::json!({
                ".git": "gitdir: /repo/.git/worktrees/local",
                "node_modules": { "oxlint": { "package.json": r#"{ "version": "1.21.0" }"# } },
            }),
        )
        .await;

        let probe = |root: &'static str| {
            let fs = fs.clone();
            async move {
                InstalledToolFit::new("oxlint", ServerSharing::SameVersion)
                    .probe(Path::new(root), &[], fs.as_ref())
                    .await
            }
        };
        assert_eq!(
            probe(util::path!("/worktrees/feature")).await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("oxlint@1.20.0")),
            },
            "a linked worktree lints with the repository's oxlint"
        );
        assert_eq!(
            probe(util::path!("/worktrees/feature/packages/web")).await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("oxlint@1.20.0")),
            },
            "a folder inside a linked worktree lints with the repository's oxlint"
        );
        assert_eq!(
            probe(util::path!("/worktrees/local")).await,
            ProjectFit {
                serves: true,
                installation: Some(gpui::SharedString::new_static("oxlint@1.21.0")),
            },
            "the worktree's own oxlint overrides the repository's"
        );
    }

    #[gpui::test]
    async fn linked_worktrees_resolve_packages_from_worktree_then_repository(
        cx: &mut gpui::TestAppContext,
    ) {
        let fs = ::fs::FakeFs::new(cx.executor());
        fs.insert_tree(
            util::path!("/repo"),
            serde_json::json!({
                ".git": {
                    "worktrees": {
                        "feature": { "commondir": "../../" },
                    },
                },
                "packages": { "web": {} },
            }),
        )
        .await;
        fs.insert_tree(
            util::path!("/plain"),
            serde_json::json!({
                ".git": { "HEAD": "ref: refs/heads/main" },
                "packages": { "web": {} },
            }),
        )
        .await;
        fs.insert_tree(
            util::path!("/worktrees/feature"),
            serde_json::json!({
                ".git": "gitdir: /repo/.git/worktrees/feature",
                "packages": { "web": {} },
            }),
        )
        .await;

        assert_eq!(
            ::fs::linked_worktree_for_path(
                fs.as_ref(),
                Path::new(util::path!("/worktrees/feature/packages/web"))
            )
            .await,
            Some(::fs::LinkedWorktree {
                worktree_root: PathBuf::from(util::path!("/worktrees/feature")),
                main_repository_root: PathBuf::from(util::path!("/repo")),
            })
        );
        assert_eq!(
            ::fs::linked_worktree_for_path(
                fs.as_ref(),
                Path::new(util::path!("/repo/packages/web"))
            )
            .await,
            None,
            "a normal checkout with a .git directory has no main repository fallback"
        );
        assert_eq!(
            ::fs::linked_worktree_for_path(
                fs.as_ref(),
                Path::new(util::path!("/plain/packages/web"))
            )
            .await,
            None
        );
        assert_eq!(
            language::package_resolution_directories(
                fs.as_ref(),
                Path::new(util::path!("/worktrees/feature/packages/web"))
            )
            .await,
            vec![
                PathBuf::from(util::path!("/worktrees/feature/packages/web")),
                PathBuf::from(util::path!("/worktrees/feature/packages")),
                PathBuf::from(util::path!("/worktrees/feature")),
                PathBuf::from(util::path!("/worktrees")),
                PathBuf::from("/"),
                PathBuf::from(util::path!("/repo")),
            ]
        );
        assert_eq!(
            language::package_resolution_directories(
                fs.as_ref(),
                Path::new(util::path!("/repo/packages/web"))
            )
            .await,
            vec![
                PathBuf::from(util::path!("/repo/packages/web")),
                PathBuf::from(util::path!("/repo/packages")),
                PathBuf::from(util::path!("/repo")),
                PathBuf::from("/"),
            ],
            "a normal checkout only resolves through its own ancestors"
        );
    }

    #[test]
    fn server_activation_gates_exactly_the_project_specific_servers() {
        let mut gated: Vec<&str> = SERVER_ACTIVATIONS
            .iter()
            .map(|activation| activation.server)
            .collect();
        gated.sort_unstable();
        assert_eq!(
            gated,
            [
                "basedpyright",
                "biome",
                "eslint",
                "gradle-language-server",
                "jdtls",
                "marksman",
                "oxlint",
                "roslyn"
            ]
        );
    }

    #[test]
    fn server_activation_never_gates_core_servers() {
        for server in [
            "tsgo",
            "rust-analyzer",
            "json-language-server",
            "yaml-language-server",
        ] {
            assert!(
                SERVER_ACTIVATIONS
                    .iter()
                    .all(|activation| activation.server != server),
                "{server} must always be eligible to start"
            );
        }
    }

    #[test]
    fn server_activation_biome_follows_config_files_and_dependency() {
        for path in [
            "biome.json",
            "biome.jsonc",
            ".biome.json",
            ".biome.jsonc",
            "packages/web/biome.json",
            "packages/ui/.biome.jsonc",
        ] {
            assert!(matches("biome", path), "{path} should activate biome");
        }
        for path in [
            "src/biome.ts",
            "biome.json.bak",
            "package.json",
            "tsconfig.json",
        ] {
            assert!(!matches("biome", path), "{path} should not activate biome");
        }
        let rule = rule_for("biome");
        assert!(rule.is_dependency("@biomejs/biome"));
        assert!(!rule.is_dependency("@biomejs/cli-darwin-arm64"));
        assert_eq!(
            rule.manifest_declares_dependency(
                r#"{"devDependencies": {"@biomejs/biome": "^2.6.2"}}"#
            ),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"devDependencies": {"oxlint": "^1.89"}}"#),
            Some(false)
        );
    }

    #[test]
    fn server_activation_eslint_follows_config_files() {
        for path in [
            "eslint.config.js",
            "eslint.config.mjs",
            "eslint.config.ts",
            "apps/web/eslint.config.cjs",
            ".eslintrc",
            ".eslintrc.json",
            "packages/ui/.eslintrc.yml",
        ] {
            assert!(matches("eslint", path), "{path} should activate eslint");
        }
        for path in [
            "eslint.config.json",
            "src/eslint.ts",
            "package.json",
            "tsconfig.json",
        ] {
            assert!(
                !matches("eslint", path),
                "{path} should not activate eslint"
            );
        }
        let rule = rule_for("eslint");
        assert_eq!(
            rule.manifest_activates(r#"{"devDependencies": {"eslint": "^9"}}"#),
            Some(false),
            "ESLint without a configuration lints nothing"
        );
        assert_eq!(
            rule.manifest_activates(r#"{"eslintConfig": {"extends": "eslint:recommended"}}"#),
            Some(true),
            "ESLint 8 reads its configuration from package.json too"
        );
    }

    #[test]
    fn server_activation_oxlint_follows_config_files_and_dependency() {
        for path in [
            ".oxlintrc.json",
            ".oxlintrc.jsonc",
            "oxlint.config.ts",
            "oxlint.config.mts",
            "packages/web/.oxlintrc.json",
        ] {
            assert!(matches("oxlint", path), "{path} should activate oxlint");
        }
        for path in [
            "eslint.config.js",
            "src/oxlint.ts",
            ".oxlintrc.json.bak",
            "oxlint.config.mjs",
        ] {
            assert!(
                !matches("oxlint", path),
                "{path} should not activate oxlint"
            );
        }
        let rule = rule_for("oxlint");
        assert!(rule.is_dependency("oxlint"));
        assert!(!rule.is_dependency("oxlint-tsgolint"));
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"devDependencies": {"oxlint": "^1.89"}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_declares_dependency(r#"{"devDependencies": {"eslint": "^9"}}"#),
            Some(false)
        );
    }

    #[test]
    fn server_activation_roslyn_follows_dotnet_project_files() {
        for path in [
            "App.sln",
            "App.slnx",
            "src/App/App.csproj",
            "nested/dir/Lib.csproj",
        ] {
            assert!(matches("roslyn", path), "{path} should activate roslyn");
        }
        for path in ["Program.cs", "App.fsproj", "solution.txt", "csproj"] {
            assert!(
                !matches("roslyn", path),
                "{path} should not activate roslyn"
            );
        }
        assert!(!rule_for("roslyn").has_package_dependencies());
    }

    #[test]
    fn server_activation_jdtls_follows_java_build_files() {
        for path in [
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            ".project",
            ".classpath",
            "services/api/pom.xml",
        ] {
            assert!(matches("jdtls", path), "{path} should activate jdtls");
        }
        for path in ["Main.java", "gradle.properties", "pom.xml.bak"] {
            assert!(!matches("jdtls", path), "{path} should not activate jdtls");
        }
    }

    #[test]
    fn server_activation_gradle_language_server_ignores_maven_and_eclipse_files() {
        for path in [
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "app/build.gradle.kts",
        ] {
            assert!(
                matches("gradle-language-server", path),
                "{path} should activate gradle-language-server"
            );
        }
        for path in ["pom.xml", ".project", ".classpath", "gradle.properties"] {
            assert!(
                !matches("gradle-language-server", path),
                "{path} should not activate gradle-language-server"
            );
        }
    }

    #[test]
    fn server_activation_marksman_follows_notes_project_markers() {
        for path in [
            ".marksman.toml",
            ".obsidian",
            "mkdocs.yml",
            "mkdocs.yaml",
            "book.toml",
            "docs/mkdocs.yml",
        ] {
            assert!(matches("marksman", path), "{path} should activate marksman");
        }
        for path in ["README.md", "Cargo.toml", "docs/index.md"] {
            assert!(
                !matches("marksman", path),
                "{path} should not activate marksman"
            );
        }
    }

    #[test]
    fn server_activation_basedpyright_follows_root_python_project_markers() {
        for path in [
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "requirements-dev.txt",
            "requirements_test.txt",
            "requirements/base.txt",
            "Pipfile",
            "uv.lock",
            "poetry.lock",
            ".python-version",
        ] {
            assert!(
                matches("basedpyright", path),
                "{path} should activate basedpyright"
            );
        }
        for path in [
            "main.py",
            "src/app/__init__.py",
            "pyproject.toml.bak",
            "package.json",
            "services/api/pyproject.toml",
            ".venv/lib/python3.12/site-packages/six/setup.py",
            "node_modules/node-gyp/gyp/pyproject.toml",
            "target/debug/build/pyo3-build-config/out/setup.cfg",
        ] {
            assert!(
                !matches("basedpyright", path),
                "{path} should not activate basedpyright"
            );
        }
        assert!(!rule_for("basedpyright").has_package_dependencies());
    }

    #[test]
    fn server_activation_basedpyright_starts_for_a_python_project_root() {
        assert!(activates_for_worktree(
            "basedpyright",
            &[
                "pyproject.toml",
                "src/app/__init__.py",
                ".venv/pyvenv.cfg",
                ".venv/lib/python3.12/site-packages/six.py",
            ]
        ));
        assert!(activates_for_worktree(
            "basedpyright",
            &["requirements.txt", "manage.py", "app/views.py"]
        ));
    }

    #[test]
    fn server_activation_basedpyright_ignores_markers_inside_ignored_directories() {
        assert!(
            !activates_for_worktree(
                "basedpyright",
                &[
                    "package.json",
                    "src/index.ts",
                    "node_modules/node-gyp/gyp/pyproject.toml",
                    "node_modules/node-gyp/gyp/setup.py",
                    "node_modules/node-gyp/gyp/gyp_main.py",
                ]
            ),
            "node-gyp's bundled Python must not turn a Node project into a Python one"
        );
        assert!(
            !activates_for_worktree(
                "basedpyright",
                &[
                    "scripts/build.py",
                    ".venv/pyvenv.cfg",
                    ".venv/src/editable-package/setup.py",
                    ".venv/src/editable-package/requirements.txt",
                    ".venv/lib/python3.12/site-packages/six-1.16.0.dist-info/METADATA",
                ]
            ),
            "packages inside a virtual environment are not the project"
        );
        assert!(
            !activates_for_worktree(
                "basedpyright",
                &[
                    "Cargo.toml",
                    "src/lib.rs",
                    "target/debug/build/pyo3-build-config/out/pyproject.toml",
                ]
            ),
            "build output is not the project"
        );
    }

    macro_rules! activation_match_cases {
        ($($name:ident: $server:expr, $path:expr, $expected:expr;)*) => {
            $(
                #[test]
                fn $name() {
                    assert_eq!(
                        matches($server, $path),
                        $expected,
                        "{} for {}",
                        $server,
                        $path
                    );
                }
            )*
        };
    }

    activation_match_cases! {
        biome_matches_nested_jsonc_config: "biome", "packages/ui/.biome.jsonc", true;
        biome_matches_nested_root_biome_config: "biome", "services/api/biome.json", true;
        biome_rejects_backup_suffix: "biome", "biome.jsonc.bak", false;
        biome_rejects_js_config_file: "biome", "biome.config.js", false;
        eslint_matches_typescript_flat_config: "eslint", "apps/web/eslint.config.ts", true;
        eslint_matches_cts_flat_config: "eslint", "eslint.config.cts", true;
        eslint_matches_mts_flat_config: "eslint", "packages/x/eslint.config.mts", true;
        eslint_matches_cjs_flat_config: "eslint", "eslint.config.cjs", true;
        eslint_matches_legacy_eslintrc_variants: "eslint", "packages/x/.eslintrc.yaml", true;
        eslint_rejects_eslintrc_similar_names: "eslint", "src/my.eslintrc.js", false;
        eslint_rejects_non_javascript_flat_config: "eslint", "eslint.config.txt", false;
        oxlint_matches_nested_typescript_config: "oxlint", "packages/web/oxlint.config.ts", true;
        oxlint_matches_mts_config: "oxlint", "oxlint.config.mts", true;
        oxlint_rejects_tsx_config: "oxlint", "oxlint.config.tsx", false;
        oxlint_rejects_js_config: "oxlint", "oxlint.config.js", false;
        oxlint_matches_nested_jsonc_rc: "oxlint", "apps/web/.oxlintrc.jsonc", true;
        roslyn_matches_nested_csproj: "roslyn", "src/App/App.csproj", true;
        roslyn_matches_slnx_solution: "roslyn", "App.slnx", true;
        roslyn_rejects_visual_basic_project: "roslyn", "src/App/App.vbproj", false;
        roslyn_rejects_proj_extension_only: "roslyn", "csproj", false;
        jdtls_matches_nested_pom: "jdtls", "services/api/pom.xml", true;
        jdtls_matches_nested_gradle_settings: "jdtls", "apps/android/settings.gradle.kts", true;
        jdtls_rejects_pom_backup: "jdtls", "pom.xml.bak", false;
        jdtls_rejects_classpath_backup: "jdtls", ".classpath.bak", false;
        gradle_ls_matches_nested_build: "gradle-language-server", "app/build.gradle", true;
        gradle_ls_matches_nested_kts_settings: "gradle-language-server", "app/settings.gradle.kts", true;
        gradle_ls_rejects_gradle_wrapper: "gradle-language-server", "gradlew", false;
        marksman_matches_obsidian_directory_path: "marksman", ".obsidian", true;
        marksman_rejects_obsidian_minor_files: "marksman", ".obsidian/config.json", false;
        marksman_matches_inside_obsidian_vault: "marksman", "vault/notes/.balances", false;
        marksman_matches_nested_book: "marksman", "books/guide/book.toml", true;
        marksman_matches_nested_mkdocs: "marksman", "docs/mkdocs.yaml", true;
        marksman_rejects_mkdocs_backup: "marksman", "docs/mkdocs.yaml.bak", false;
        basedpyright_matches_root_requirements_glob: "basedpyright", "requirements-test.txt", true;
        basedpyright_matches_requirements_subdirectory_glob: "basedpyright", "requirements/dev.txt", true;
        basedpyright_rejects_nested_requirements_file: "basedpyright", "services/api/requirements.txt", false;
        basedpyright_rejects_pipfile_lock_marker: "basedpyright", "Pipfile.lock", false;
        basedpyright_rejects_compiled_setup_artifact: "basedpyright", "setup.pyc", false;
        basedpyright_matches_single_dot_python_version: "basedpyright", ".python-version", true;
    }

    #[test]
    fn biome_rule_reads_manifest_package_dependencies_only() {
        let rule = rule_for("biome");
        assert!(rule.reads_manifests());
        assert!(rule.has_package_dependencies());
        assert_eq!(
            rule.manifest_activates(r#"{"devDependencies":{"@biomejs/biome":"2.0.0"}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"dependencies":{"prettier":"3.0.0"}}"#),
            Some(false)
        );
    }

    #[test]
    fn eslint_rule_activates_from_manifest_field_not_dependency() {
        let rule = rule_for("eslint");
        assert!(rule.reads_manifests());
        assert!(!rule.has_package_dependencies());
        assert_eq!(
            rule.manifest_activates(r#"{"devDependencies":{"eslint":"9.0.0"}}"#),
            Some(false)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"eslintConfig":{"rules":{}}}"#),
            Some(true)
        );
    }

    #[test]
    fn oxlint_rule_activates_from_dependency_and_rejects_other_linters() {
        let rule = rule_for("oxlint");
        assert!(rule.reads_manifests());
        assert_eq!(
            rule.manifest_activates(r#"{"dependencies":{"oxlint":"1.0.0"}}"#),
            Some(true)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"dependencies":{"eslint":"9.0.0"}}"#),
            Some(false)
        );
        assert_eq!(
            rule.manifest_activates(r#"{"oxlintConfig":{}}"#),
            Some(false)
        );
    }

    #[test]
    fn rules_without_manifest_activation_do_not_claim_to_read_manifests() {
        for server in [
            "basedpyright",
            "roslyn",
            "jdtls",
            "gradle-language-server",
            "marksman",
        ] {
            let rule = rule_for(server);
            assert!(!rule.reads_manifests(), "{server}");
            assert!(!rule.has_package_dependencies(), "{server}");
            assert_eq!(
                rule.manifest_activates(r#"{"dependencies":{"oxlint":"1.0.0"}}"#),
                Some(false),
                "{server}"
            );
        }
    }

    #[test]
    fn every_server_activation_rule_has_workspace_patterns() {
        for activation in SERVER_ACTIVATIONS {
            let rule = rule_for(activation.server);
            assert!(rule.has_workspace_files(), "{}", activation.server);
            assert!(!rule.matches_workspace_file(""), "{}", activation.server);
        }
    }

    #[test]
    fn server_activation_names_are_unique() {
        let mut names: Vec<&str> = SERVER_ACTIVATIONS
            .iter()
            .map(|activation| activation.server)
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn basedpyright_activates_only_from_worktree_root_entries() {
        assert!(!activates_for_worktree(
            "basedpyright",
            &["src/requirements.txt", "src/app.py"]
        ));
        assert!(activates_for_worktree(
            "basedpyright",
            &["requirements.txt", "src/app.py"]
        ));
    }

    #[test]
    fn biome_activation_follows_config_file_entries() {
        assert!(activates_for_worktree(
            "biome",
            &["biome.json", "src/index.ts"]
        ));
        assert!(activates_for_worktree(
            "biome",
            &["packages/web/biome.jsonc", "src/index.ts"]
        ));
        assert!(!activates_for_worktree(
            "biome",
            &["package.json", "src/index.ts"]
        ));
    }
}
