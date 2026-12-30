#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files
)]
use futures::FutureExt as _;
use gpui::{App, SharedString, UpdateGlobal};
use node_runtime::NodeRuntime;
use project::Fs;
use python::PyprojectTomlManifestProvider;
use rust::CargoManifestProvider;
use settings::{SemanticTokenRules, SettingsStore};
use smol::stream::StreamExt;
use std::sync::Arc;
use util::ResultExt;

pub use language::*;

mod bash;
mod biome;
mod c;
mod css;
mod eslint;
mod go;
mod json;
mod oxlint;
mod python;
mod rust;
mod server_activation;
mod tsgo;
mod typescript;
mod vtsls;
mod yaml;

/// A shared grammar for plain text, exposed for reuse by downstream crates.
#[cfg(feature = "tree-sitter-gitcommit")]
pub static LANGUAGE_GIT_COMMIT: std::sync::LazyLock<Arc<Language>> =
    std::sync::LazyLock::new(|| {
        Arc::new(Language::new(
            LanguageConfig {
                name: "Git Commit".into(),
                soft_wrap: Some(language::SoftWrap::EditorWidth),
                matcher: (LanguageMatcher {
                    path_suffixes: vec!["COMMIT_EDITMSG".to_owned()],
                    first_line_pattern: None,
                    ..LanguageMatcher::default()
                })
                .into(),
                line_comments: vec![Arc::from("#")],
                ..LanguageConfig::default()
            },
            Some(tree_sitter_gitcommit::LANGUAGE.into()),
        ))
    });

#[expect(clippy::too_many_lines, reason = "Has to be split")]
pub fn init(languages: Arc<LanguageRegistry>, fs: Arc<dyn Fs>, node: NodeRuntime, cx: &mut App) {
    #[cfg(feature = "load-grammars")]
    languages.register_native_grammars(grammars::native_grammars());

    let basedpyright_adapter = Arc::new(python::BasedPyrightLspAdapter::new(node.clone()));
    let biome_adapter = Arc::new(biome::BiomeLspAdapter::new(node.clone(), fs.clone()));
    let eslint_adapter = Arc::new(eslint::EsLintLspAdapter::new(node.clone(), fs.clone()));
    let json_lsp_adapter = Arc::new(json::JsonLspAdapter::new(languages.clone(), node.clone()));
    let oxlint_adapter = Arc::new(oxlint::OxlintLspAdapter::new(node.clone(), fs.clone()));
    let python_toolchain_provider = Arc::new(python::PythonToolchainProvider::new(fs.clone()));
    let rust_lsp_adapter = Arc::new(rust::RustLspAdapter);
    let tsgo_adapter = Arc::new(tsgo::TsgoLspAdapter::new(node.clone(), fs.clone()));
    let tsrs_adapter = Arc::new(tsgo::TsgoLspAdapter::tsrs(node.clone(), fs.clone()));
    let vtsls_adapter = Arc::new(vtsls::VtslsLspAdapter::new(node.clone(), fs.clone()));
    let yaml_lsp_adapter = Arc::new(yaml::YamlLspAdapter::new(node));

    let built_in_languages = [
        LanguageInfo {
            name: "bash",
            ..Default::default()
        },
        LanguageInfo {
            name: "c",
            ..Default::default()
        },
        LanguageInfo {
            name: "css",
            ..Default::default()
        },
        LanguageInfo {
            name: "diff",
            adapters: vec![],
            ..Default::default()
        },
        LanguageInfo {
            name: "go",
            semantic_token_rules: Some(go::semantic_token_rules()),
            ..Default::default()
        },
        LanguageInfo {
            name: "gomod",
            ..Default::default()
        },
        LanguageInfo {
            name: "gowork",
            ..Default::default()
        },
        LanguageInfo {
            name: "json",
            adapters: vec![json_lsp_adapter.clone()],
            ..Default::default()
        },
        LanguageInfo {
            name: "jsonc",
            adapters: vec![json_lsp_adapter],
            ..Default::default()
        },
        LanguageInfo {
            name: "markdown",
            adapters: vec![],
            ..Default::default()
        },
        LanguageInfo {
            name: "markdown-inline",
            adapters: vec![],
            ..Default::default()
        },
        LanguageInfo {
            name: "python",
            adapters: vec![basedpyright_adapter],
            toolchain: Some(python_toolchain_provider),
            manifest_name: Some(SharedString::new_static("pyproject.toml").into()),
            semantic_token_rules: Some(python::semantic_token_rules()),
        },
        LanguageInfo {
            name: "rust",
            adapters: vec![rust_lsp_adapter],
            manifest_name: Some(SharedString::new_static("Cargo.toml").into()),
            semantic_token_rules: Some(rust::semantic_token_rules()),
            ..Default::default()
        },
        LanguageInfo {
            name: "tsx",
            adapters: vec![tsgo_adapter.clone(), vtsls_adapter.clone()],
            ..Default::default()
        },
        LanguageInfo {
            name: "typescript",
            adapters: vec![tsgo_adapter.clone(), vtsls_adapter.clone()],
            ..Default::default()
        },
        LanguageInfo {
            name: "javascript",
            adapters: vec![tsgo_adapter.clone(), vtsls_adapter.clone()],
            ..Default::default()
        },
        LanguageInfo {
            name: "jsdoc",
            adapters: vec![tsgo_adapter.clone()],
            ..Default::default()
        },
        LanguageInfo {
            name: "regex",
            adapters: vec![],
            ..Default::default()
        },
        LanguageInfo {
            name: "yaml",
            adapters: vec![yaml_lsp_adapter],
            ..Default::default()
        },
        LanguageInfo {
            name: "gitcommit",
            ..Default::default()
        },
        LanguageInfo {
            name: "gitcommit-message",
            ..Default::default()
        },
        LanguageInfo {
            name: "zed-keybind-context",
            ..Default::default()
        },
    ];

    for registration in built_in_languages {
        register_language(
            &languages,
            registration.name,
            registration.adapters,
            registration.toolchain,
            registration.manifest_name,
            registration.semantic_token_rules,
            cx,
        );
    }

    for name in grammars::HIGHLIGHT_ONLY_LANGUAGES {
        register_highlight_only_language(&languages, name);
    }

    languages.register_available_lsp_adapter(
        LanguageServerName::new_static("biome"),
        biome_adapter.clone(),
    );
    languages.register_available_lsp_adapter(
        LanguageServerName("eslint".into()),
        eslint_adapter.clone(),
    );
    languages.register_available_lsp_adapter(
        LanguageServerName::new_static("oxlint"),
        oxlint_adapter.clone(),
    );
    languages.register_available_lsp_adapter(LanguageServerName("tsgo".into()), tsgo_adapter);
    languages
        .register_available_lsp_adapter(LanguageServerName::new_static("vtsls"), vtsls_adapter);
    // Available but in no language's adapters, so `"..."` in `language_servers` doesn't start it
    // next to tsgo; `["tsrs", "!tsgo", "..."]` switches to it.
    languages.register_available_lsp_adapter(LanguageServerName("tsrs".into()), tsrs_adapter);

    let linted_languages = ["TSX", "TypeScript", "JavaScript", "Svelte"];
    for language in linted_languages {
        languages.register_lsp_adapter(language.into(), biome_adapter.clone());
        languages.register_lsp_adapter(language.into(), eslint_adapter.clone());
        languages.register_lsp_adapter(language.into(), oxlint_adapter.clone());
    }

    for language in ["JSON", "JSONC", "CSS", "GraphQL"] {
        languages.register_lsp_adapter(language.into(), biome_adapter.clone());
    }

    server_activation::register(&languages);
    languages.register_server_project_fit(
        LanguageServerName::new_static("tsgo"),
        Arc::new(tsgo::TypeScriptServerFit::tsgo()),
    );
    languages.register_server_project_fit(
        LanguageServerName::new_static("vtsls"),
        Arc::new(tsgo::TypeScriptServerFit::vtsls()),
    );
    // One ESLint server for several folders loads a plugin that they resolve from the same
    // `node_modules` once, and typescript-eslint then fails to parse the files of every folder but
    // the first. Sharing saves next to nothing either: the memory goes to each folder's types.
    languages.register_server_project_fit(
        LanguageServerName::new_static("eslint"),
        Arc::new(server_activation::InstalledToolFit::new(
            "eslint",
            server_activation::ServerSharing::Never,
        )),
    );
    languages.register_server_project_fit(
        LanguageServerName::new_static("oxlint"),
        Arc::new(server_activation::InstalledToolFit::new(
            oxlint::PROJECT_PACKAGE,
            server_activation::ServerSharing::SameVersion,
        )),
    );
    // Biome also runs from `PATH` in projects that do not install it, such as ones formatting
    // only JSON and CSS, so it starts wherever it is configured.
    languages.register_server_project_packages(
        LanguageServerName::new_static("biome"),
        &[biome::PROJECT_PACKAGE],
    );

    let mut subscription = languages.subscribe();
    let mut prev_language_settings = languages.language_settings();

    cx.spawn(async move |cx| {
        while subscription.next().await.is_some() {
            let language_settings = languages.language_settings();
            if language_settings != prev_language_settings {
                cx.update(|cx| {
                    SettingsStore::update_global(cx, |settings, cx| {
                        settings
                            .set_extension_settings(
                                settings::ExtensionsSettingsContent {
                                    all_languages: language_settings.clone(),
                                },
                                cx,
                            )
                            .log_err();
                    });
                });
                prev_language_settings = language_settings;
            }
        }
        anyhow::Ok(())
    })
    .detach();
    let manifest_providers: [Arc<dyn ManifestProvider>; 2] = [
        Arc::from(CargoManifestProvider),
        Arc::from(PyprojectTomlManifestProvider),
    ];
    for provider in manifest_providers {
        project::ManifestProvidersStore::global(cx).register(provider);
    }
}

#[derive(Default)]
struct LanguageInfo {
    name: &'static str,
    adapters: Vec<Arc<dyn LspAdapter>>,
    toolchain: Option<Arc<dyn ToolchainLister>>,
    manifest_name: Option<ManifestName>,
    semantic_token_rules: Option<SemanticTokenRules>,
}

fn register_language(
    languages: &LanguageRegistry,
    name: &'static str,
    adapters: Vec<Arc<dyn LspAdapter>>,
    toolchain: Option<Arc<dyn ToolchainLister>>,
    manifest_name: Option<ManifestName>,
    semantic_token_rules: Option<SemanticTokenRules>,
    cx: &mut App,
) {
    let config = load_config(name);
    if let Some(rules) = &semantic_token_rules {
        SettingsStore::update_global(cx, |store, cx| {
            store.set_language_semantic_token_rules(config.name.0.clone(), rules.clone(), cx);
        });
    }
    for adapter in adapters {
        languages.register_lsp_adapter(config.name.clone(), adapter);
    }
    languages.register_language(
        config.name.clone(),
        config.grammar.clone(),
        config.matcher.clone(),
        config.hidden,
        manifest_name.clone(),
        Arc::new(move || {
            let config = config.clone();
            let toolchain = toolchain.clone();
            let manifest_name = manifest_name.clone();
            async move {
                Ok(LoadedLanguage {
                    config,
                    queries: grammars::load_queries(name),
                    toolchain_provider: toolchain,
                    manifest_name,
                })
            }
            .boxed()
        }),
    );
}

fn register_highlight_only_language(languages: &LanguageRegistry, name: &'static str) {
    let config = load_config(name);
    languages.register_replaceable_language(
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
                    queries: grammars::load_queries(name),
                    toolchain_provider: None,
                    manifest_name: None,
                })
            }
            .boxed()
        }),
    );
}

#[cfg(any(test, feature = "test-support"))]
#[expect(clippy::unwrap_used, reason = "Has to return an error")]
pub fn language(name: &str, grammar: tree_sitter::Language) -> Arc<Language> {
    Arc::new(
        Language::new(grammars::load_config(name), Some(grammar))
            .with_queries(grammars::load_queries(name))
            .unwrap(),
    )
}

fn load_config(name: &str) -> LanguageConfig {
    let grammars_loaded = cfg!(any(feature = "load-grammars", test));
    grammars::load_config_for_feature(name, grammars_loaded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, TestAppContext};
    use std::path::Path;
    use theme::SyntaxTheme;

    fn highlight_only_registry(cx: &mut TestAppContext) -> Arc<LanguageRegistry> {
        let languages = Arc::new(LanguageRegistry::test(cx.executor()));
        languages.register_native_grammars(grammars::native_grammars());
        for name in grammars::HIGHLIGHT_ONLY_LANGUAGES {
            register_highlight_only_language(&languages, name);
        }
        languages
    }

    fn language_name_for_path(languages: &Arc<LanguageRegistry>, path: &str) -> Option<String> {
        languages
            .language_for_file_path(Path::new(path))
            .and_then(|language_id| languages.language_name_for_id(language_id))
            .map(|name| name.to_string())
    }

    #[gpui::test]
    async fn highlight_only_languages_load_with_highlights(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        for name in grammars::HIGHLIGHT_ONLY_LANGUAGES {
            let config = load_config(name);
            let language = languages
                .language_for_name(config.name.as_ref())
                .await
                .unwrap_or_else(|error| panic!("failed to load {name}: {error:#}"));
            let grammar = language
                .grammar()
                .unwrap_or_else(|| panic!("{name} has no grammar"));
            let highlights = grammar
                .highlights_config
                .as_ref()
                .unwrap_or_else(|| panic!("{name} has no highlights"));
            assert!(
                highlights.query.pattern_count() > 0,
                "{name} has an empty highlights query"
            );
        }
    }

    #[gpui::test]
    fn highlight_only_languages_are_detected_from_paths(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        for (path, expected) in [
            ("ci/Jenkinsfile", "Groovy"),
            ("deploy.jenkinsfile", "Groovy"),
            ("build.gradle", "Groovy"),
            ("build.gradle.kts", "Kotlin"),
            ("Dockerfile", "Dockerfile"),
            ("api.Dockerfile", "Dockerfile"),
            ("Containerfile", "Dockerfile"),
            ("Cargo.toml", "TOML"),
            ("Cargo.lock", "TOML"),
            ("Makefile", "Makefile"),
            ("CMakeLists.txt", "CMake"),
            ("main.tf", "HCL"),
            ("pom.xml", "XML"),
            ("App.csproj", "XML"),
            ("index.html", "HTML"),
            ("styles.scss", "SCSS"),
            ("App.vue", "Vue.js"),
            ("App.svelte", "Svelte"),
            ("etc/nginx.conf", "Nginx"),
            ("app.conf", "ini"),
            ("app.properties", "ini"),
            (".editorconfig", "ini"),
            (".gitattributes", "Git Attributes"),
            ("home/.ssh/config", "SSH Config"),
            ("project/.git/config", "ini"),
            ("schema.prisma", "Prisma"),
            ("schema.graphql", "GraphQL"),
            ("service.proto", "Proto"),
            ("query.sql", "SQL"),
            ("Main.java", "Java"),
            ("Program.cs", "CSharp"),
            ("main.cpp", "C++"),
            ("header.h", "C++"),
            ("Gemfile", "Ruby"),
            ("script.ps1", "PowerShell"),
            ("justfile", "Just"),
        ] {
            assert_eq!(
                language_name_for_path(&languages, path).as_deref(),
                Some(expected),
                "{path}"
            );
        }
    }

    #[gpui::test]
    async fn code_blocks_find_their_language_by_common_names(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            for name in [
                "bash",
                "css",
                "diff",
                "go",
                "javascript",
                "json",
                "jsonc",
                "markdown",
                "python",
                "rust",
                "tsx",
                "typescript",
                "yaml",
            ] {
                register_language(&languages, name, Vec::new(), None, None, None, cx);
            }
        });

        for (expected, names) in [
            ("Shell Script", &["shell", "sh", "bash", "zsh"][..]),
            ("Go", &["go", "golang"]),
            ("Rust", &["rust", "rs"]),
            ("Python", &["python", "py"]),
            ("TypeScript", &["typescript", "ts"]),
            ("TSX", &["tsx", "typescriptreact"]),
            (
                "JavaScript",
                &["javascript", "js", "jsx", "javascriptreact"],
            ),
            ("JSON", &["json"]),
            ("JSONC", &["jsonc"]),
            ("YAML", &["yaml", "yml"]),
            ("CSS", &["css"]),
            ("HTML", &["html"]),
            ("Markdown", &["markdown", "md"]),
            ("Diff", &["diff", "patch"]),
            ("Dockerfile", &["dockerfile", "docker"]),
            ("Makefile", &["makefile", "make"]),
            ("SQL", &["sql", "postgresql", "mysql"]),
            ("HCL", &["hcl", "terraform", "tf"]),
            ("CSharp", &["csharp", "c#", "cs"]),
            ("C++", &["c++", "cpp"]),
        ] {
            for name in names {
                let language = languages
                    .language_for_name_or_extension(name)
                    .await
                    .unwrap_or_else(|error| panic!("{name}: {error:#}"));
                assert_eq!(language.name().as_ref(), expected, "{name}");
            }
        }
    }

    async fn assert_highlights(
        languages: &Arc<LanguageRegistry>,
        language_name: &str,
        capture_names: &[&'static str],
        source: &str,
        expected_highlights: &[(&str, &str)],
    ) {
        let language = languages.language_for_name(language_name).await.unwrap();
        let theme = SyntaxTheme::new_test(capture_names.iter().map(|name| (*name, gpui::red())));
        language.set_theme(&theme);

        let highlights = language
            .highlight_text(&source.into(), 0..source.len())
            .into_iter()
            .filter_map(|(range, id)| Some((source.get(range)?, theme.get_capture_name(id)?)))
            .collect::<Vec<_>>();

        for expected in expected_highlights {
            assert!(
                highlights.contains(expected),
                "{language_name}: missing {expected:?} in {highlights:?}"
            );
        }
    }

    async fn parsed_buffer(
        languages: &Arc<LanguageRegistry>,
        language_name: &str,
        injected_language_names: &[&str],
        source: &str,
        cx: &mut TestAppContext,
    ) -> BufferSnapshot {
        for name in injected_language_names {
            languages.language_for_name(name).await.unwrap();
        }
        let language = languages.language_for_name(language_name).await.unwrap();
        let buffer = cx.new(|cx| {
            let mut buffer = Buffer::local(source, cx);
            buffer.set_language_registry(languages.clone());
            buffer.set_language(Some(language), cx);
            buffer
        });
        cx.executor().run_until_parked();
        buffer.read_with(cx, |buffer, _| buffer.snapshot())
    }

    #[gpui::test]
    async fn jenkinsfile_is_highlighted(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        assert_highlights(
            &languages,
            "Groovy",
            &["comment", "keyword", "function", "string"],
            "// Build\npipeline {\n  stages { stage('Test') { steps { sh 'make' } } }\n}\n",
            &[
                ("// Build", "comment"),
                ("pipeline", "keyword"),
                ("stage", "function"),
                ("'Test'", "string"),
                ("sh", "function"),
                ("'make'", "string"),
            ],
        )
        .await;
    }

    #[gpui::test]
    async fn specific_highlights_win_over_generic_ones(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        let capture_names = [
            "function",
            "function.builtin",
            "function.method",
            "namespace",
            "number",
            "property",
            "string",
            "string.regex",
            "tag",
            "type",
            "variable",
            "variable.parameter",
        ];
        let cases: [(&str, &str, &[(&str, &str)]); 8] = [
            (
                "KDL",
                "node key=1\n",
                &[("node", "type"), ("key", "property")],
            ),
            (
                "Typst",
                "#foo(calc.max(1))\n",
                &[("foo", "function"), ("max", "function.method")],
            ),
            (
                "Nix",
                "{ pkgs }: f (toString 1)\n",
                &[
                    ("pkgs", "variable.parameter"),
                    ("f", "function"),
                    ("toString", "function.builtin"),
                ],
            ),
            (
                "SQL",
                "SELECT 42, 1.5 FROM t;\n",
                &[("42", "number"), ("1.5", "number")],
            ),
            (
                "Rego",
                "package p\n\nallow {\n\tstartswith(\"abc\", 2)\n}\n",
                &[("\"abc\"", "string"), ("2", "number")],
            ),
            ("AWK", "/foo/ { print }\n", &[("/foo/", "string.regex")]),
            ("Starlark", "native.foo()\n", &[("foo", "function")]),
            ("jq", "def double: . * 2; .\n", &[("double", "function")]),
        ];

        for (language_name, source, expected_highlights) in cases {
            assert_highlights(
                &languages,
                language_name,
                &capture_names,
                source,
                expected_highlights,
            )
            .await;
        }
    }

    #[gpui::test]
    async fn html_around_php_is_parsed_as_html(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
        });
        let languages = highlight_only_registry(cx);
        let source = "<?php echo 1; ?>\n<div></div>\n";

        let snapshot = parsed_buffer(&languages, "PHP", &["HTML"], source, cx).await;

        let language = snapshot.language_at(source.find("div").unwrap()).unwrap();
        assert_eq!(language.name().as_ref(), "HTML");
    }

    #[gpui::test]
    async fn style_blocks_are_parsed_once_in_their_own_language(cx: &mut TestAppContext) {
        let languages = highlight_only_registry(cx);
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            register_language(&languages, "css", Vec::new(), None, None, None, cx);
        });
        let source = concat!(
            "<style>a {}</style>\n",
            "<style lang=\"postcss\">b {}</style>\n",
            "<style lang=\"scss\">c {}</style>\n",
            "<style lang=\"css\">d {}</style>\n",
        );

        for host in ["Vue.js", "Svelte"] {
            let snapshot = parsed_buffer(&languages, host, &["CSS", "SCSS"], source, cx).await;

            let style_layers = snapshot
                .syntax_layers()
                .filter(|layer| layer.language.name().as_ref() != host)
                .map(|layer| {
                    format!(
                        "{}: {}",
                        layer.language.name().as_ref(),
                        &source[layer.node().byte_range()]
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                style_layers,
                ["CSS: a {}", "CSS: b {}", "SCSS: c {}", "CSS: d {}"],
                "{host}"
            );
        }
    }

    #[gpui::test]
    async fn gitcommit_hash_lines_are_comments_only_in_a_template_message(cx: &mut TestAppContext) {
        let languages = Arc::new(LanguageRegistry::test(cx.executor()));
        languages.register_native_grammars(grammars::native_grammars());
        cx.update(|cx| {
            let settings = SettingsStore::test(cx);
            cx.set_global(settings);
            for name in ["gitcommit", "gitcommit-message"] {
                register_language(&languages, name, Vec::new(), None, None, None, cx);
            }
        });

        let source = "Subject line\n\n# Please enter a commit message\n";
        let theme =
            SyntaxTheme::new_test([("comment", gpui::red()), ("markup.heading", gpui::red())]);
        let highlights = |language: &Arc<Language>| {
            language.set_theme(&theme);
            language
                .highlight_text(&source.into(), 0..source.len())
                .into_iter()
                .filter_map(|(range, id)| Some((source.get(range)?, theme.get_capture_name(id)?)))
                .collect::<Vec<_>>()
        };

        let template_message = languages.language_for_name("Git Commit").await.unwrap();
        assert!(
            highlights(&template_message).contains(&("# Please enter a commit message", "comment")),
            "a template or merge message keeps its # lines as comments"
        );

        let own_message = languages
            .language_for_name("Git Commit Message")
            .await
            .unwrap();
        let own_highlights = highlights(&own_message);
        assert!(
            !own_highlights.contains(&("# Please enter a commit message", "comment")),
            "a message of one's own does not highlight its # lines as comments: {own_highlights:?}"
        );
        assert!(
            own_highlights.contains(&("Subject line", "markup.heading")),
            "the subject still parses as a subject: {own_highlights:?}"
        );
    }
}
