use crate::{
    ExtensionIndex, ExtensionIndexEntry, ExtensionIndexLanguageEntry, ExtensionIndexThemeEntry,
    ExtensionManifest, ExtensionStore, GrammarManifestEntry, RELOAD_DEBOUNCE_DURATION,
    SchemaVersion, load_plugin_queries,
};
use collections::BTreeMap;
use extension::ExtensionHostProxy;
use fs::{FakeFs, Fs, RemoveOptions};
use gpui::{AppContext as _, BackgroundExecutor, Entity, TaskExt, TestAppContext};
use http_client::FakeHttpClient;
use language::{LanguageConfig, LanguageMatcher, LanguageName, LanguageRegistry, QueryFiles};
use language_extension::LspAccess;
use node_runtime::NodeRuntime;
use serde_json::json;
use settings::SettingsStore;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use theme::ThemeRegistry;
use util::rel_path::rel_path_buf;

#[cfg(test)]
#[ctor::ctor(unsafe)]
fn init_logger() {
    zlog::init_test();
}

#[gpui::test]
async fn test_load_plugin_queries(executor: BackgroundExecutor) {
    let fs = FakeFs::new(executor);
    fs.insert_tree(
        "/queries",
        json!({
            "highlights.scm": "highlight query",
            "outline.scm": "outline query",
            "highlights_extra.scm": "ignored query",
            "locals.scm": "unrelated query",
        }),
    )
    .await;

    let queries = load_plugin_queries(
        fs.clone(),
        Path::new("/queries"),
        Some(QueryFiles::HIGHLIGHTS),
    )
    .await;
    assert_eq!(queries.highlights.as_deref(), Some("highlight query"));
    assert!(queries.outline.is_none());
    assert!(queries.brackets.is_none());

    let queries = load_plugin_queries(fs, Path::new("/queries"), None).await;
    assert_eq!(queries.highlights.as_deref(), Some("highlight query"));
    assert_eq!(queries.outline.as_deref(), Some("outline query"));
    assert!(queries.brackets.is_none());
}

#[gpui::test]
#[expect(clippy::too_many_lines, reason = "Has to be split")]
async fn test_extension_store(cx: &mut TestAppContext) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    let http_client = FakeHttpClient::with_200_response();

    fs.insert_tree(
        "/the-extension-dir",
        json!({
            "installed": {
                "zed-monokai": {
                    "extension.json": r#"{
                        "id": "zed-monokai",
                        "name": "Zed Monokai",
                        "version": "2.0.0",
                        "themes": {
                            "Monokai Dark": "themes/monokai.json",
                            "Monokai Light": "themes/monokai.json",
                            "Monokai Pro Dark": "themes/monokai-pro.json",
                            "Monokai Pro Light": "themes/monokai-pro.json"
                        }
                    }"#,
                    "themes": {
                        "monokai.json": r#"{
                            "name": "Monokai",
                            "author": "Someone",
                            "themes": [
                                {
                                    "name": "Monokai Dark",
                                    "appearance": "dark",
                                    "style": {}
                                },
                                {
                                    "name": "Monokai Light",
                                    "appearance": "light",
                                    "style": {}
                                }
                            ]
                        }"#,
                        "monokai-pro.json": r#"{
                            "name": "Monokai Pro",
                            "author": "Someone",
                            "themes": [
                                {
                                    "name": "Monokai Pro Dark",
                                    "appearance": "dark",
                                    "style": {}
                                },
                                {
                                    "name": "Monokai Pro Light",
                                    "appearance": "light",
                                    "style": {}
                                }
                            ]
                        }"#,
                    }
                },
                "zed-python": {
                    "extension.json": r#"{
                        "id": "zed-python",
                        "name": "Zed Python",
                        "version": "1.0.0",
                        "grammars": {
                            "python": "grammars/python.wasm",
                            "c": "grammars/c.wasm"
                        },
                        "languages": {
                            "python": "languages/python",
                            "c": "languages/c"
                        }
                    }"#,
                    "grammars": {
                        "python.wasm": "",
                        "c.wasm": "",
                    },
                    "languages": {
                        "python": {
                            "config.toml": r#"
                                name = "Python"
                                grammar = "python"
                                path_suffixes = ["py"]
                            "#,
                            "highlights.scm": "",
                            "outline.scm": "",
                        },
                        "c": {
                            "config.toml": r#"
                                name = "C"
                                grammar = "c"
                                path_suffixes = ["c", "h"]
                            "#,
                            "highlights.scm": "",
                        }
                    },
                }
            }
        }),
    )
    .await;

    let mut expected_index = ExtensionIndex {
        extensions: [
            (
                "zed-python".into(),
                ExtensionIndexEntry {
                    manifest: Arc::new(ExtensionManifest {
                        id: "zed-python".into(),
                        name: "Zed Python".into(),
                        version: "1.0.0".into(),
                        schema_version: SchemaVersion::ZERO,
                        description: None,
                        authors: Vec::new(),
                        repository: None,
                        themes: Default::default(),
                        icon_themes: Vec::new(),
                        lib: Default::default(),
                        languages: vec![
                            rel_path_buf("languages/c"),
                            rel_path_buf("languages/python"),
                        ],
                        grammars: [
                            ("c".into(), GrammarManifestEntry::default()),
                            ("python".into(), GrammarManifestEntry::default()),
                        ]
                        .into_iter()
                        .collect(),
                        language_servers: BTreeMap::default(),
                        snippets: None,
                        capabilities: Vec::new(),
                        debug_adapters: Default::default(),
                        debug_locators: Default::default(),
                    }),
                    dev: false,
                },
            ),
            (
                "zed-monokai".into(),
                ExtensionIndexEntry {
                    manifest: Arc::new(ExtensionManifest {
                        id: "zed-monokai".into(),
                        name: "Zed Monokai".into(),
                        version: "2.0.0".into(),
                        schema_version: SchemaVersion::ZERO,
                        description: None,
                        authors: vec![],
                        repository: None,
                        themes: vec![
                            rel_path_buf("themes/monokai-pro.json"),
                            rel_path_buf("themes/monokai.json"),
                        ],
                        icon_themes: Vec::new(),
                        lib: Default::default(),
                        languages: Default::default(),
                        grammars: BTreeMap::default(),
                        language_servers: BTreeMap::default(),
                        snippets: None,
                        capabilities: Vec::new(),
                        debug_adapters: Default::default(),
                        debug_locators: Default::default(),
                    }),
                    dev: false,
                },
            ),
        ]
        .into_iter()
        .collect(),
        languages: [
            (
                "C".into(),
                ExtensionIndexLanguageEntry {
                    extension: "zed-python".into(),
                    path: "languages/c".into(),
                    grammar: Some("c".into()),
                    hidden: false,
                    matcher: (LanguageMatcher {
                        path_suffixes: vec!["c".into(), "h".into()],
                        first_line_pattern: None,
                        ..LanguageMatcher::default()
                    })
                    .into(),
                    query_files: Some(QueryFiles::HIGHLIGHTS),
                },
            ),
            (
                "Python".into(),
                ExtensionIndexLanguageEntry {
                    extension: "zed-python".into(),
                    path: "languages/python".into(),
                    grammar: Some("python".into()),
                    hidden: false,
                    matcher: (LanguageMatcher {
                        path_suffixes: vec!["py".into()],
                        first_line_pattern: None,
                        ..LanguageMatcher::default()
                    })
                    .into(),
                    query_files: Some(QueryFiles::HIGHLIGHTS | QueryFiles::OUTLINE),
                },
            ),
        ]
        .into_iter()
        .collect(),
        themes: [
            (
                "Monokai Dark".into(),
                ExtensionIndexThemeEntry {
                    extension: "zed-monokai".into(),
                    path: "themes/monokai.json".into(),
                },
            ),
            (
                "Monokai Light".into(),
                ExtensionIndexThemeEntry {
                    extension: "zed-monokai".into(),
                    path: "themes/monokai.json".into(),
                },
            ),
            (
                "Monokai Pro Dark".into(),
                ExtensionIndexThemeEntry {
                    extension: "zed-monokai".into(),
                    path: "themes/monokai-pro.json".into(),
                },
            ),
            (
                "Monokai Pro Light".into(),
                ExtensionIndexThemeEntry {
                    extension: "zed-monokai".into(),
                    path: "themes/monokai-pro.json".into(),
                },
            ),
        ]
        .into_iter()
        .collect(),
        icon_themes: BTreeMap::default(),
    };

    let proxy = Arc::new(ExtensionHostProxy::new());
    let theme_registry = Arc::new(ThemeRegistry::new(Box::new(())));
    theme_extension::init(proxy.clone(), theme_registry.clone(), cx.executor());
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    language_extension::init(LspAccess::Noop, proxy.clone(), language_registry.clone());
    let node_runtime = NodeRuntime::unavailable();

    let store = cx.new(|cx| {
        ExtensionStore::new(
            PathBuf::from("/the-extension-dir"),
            None,
            proxy.clone(),
            fs.clone(),
            http_client.clone(),
            http_client.clone(),
            node_runtime.clone(),
            cx,
        )
    });

    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    store.read_with(cx, |store, _| {
        let index = &store.extension_index;
        assert_eq!(index.extensions, expected_index.extensions);

        for ((actual_key, actual_language), (expected_key, expected_language)) in
            index.languages.iter().zip(expected_index.languages.iter())
        {
            assert_eq!(actual_key, expected_key);
            assert_eq!(actual_language.grammar, expected_language.grammar);
            assert_eq!(actual_language.matcher, expected_language.matcher);
            assert_eq!(actual_language.hidden, expected_language.hidden);
        }
        assert_eq!(index.themes, expected_index.themes);

        assert_eq!(
            language_registry.language_names(),
            [
                LanguageName::new_static("C"),
                LanguageName::new_static("Plain Text"),
                LanguageName::new_static("Python"),
            ]
        );
    });

    fs.insert_tree(
        "/the-extension-dir/installed/zed-gruvbox",
        json!({
            "extension.json": r#"{
                "id": "zed-gruvbox",
                "name": "Zed Gruvbox",
                "version": "1.0.0",
                "themes": {
                    "Gruvbox": "themes/gruvbox.json"
                }
            }"#,
            "themes": {
                "gruvbox.json": r#"{
                    "name": "Gruvbox",
                    "author": "Someone Else",
                    "themes": [
                        {
                            "name": "Gruvbox",
                            "appearance": "dark",
                            "style": {}
                        }
                    ]
                }"#,
            }
        }),
    )
    .await;

    expected_index.extensions.insert(
        "zed-gruvbox".into(),
        ExtensionIndexEntry {
            manifest: Arc::new(ExtensionManifest {
                id: "zed-gruvbox".into(),
                name: "Zed Gruvbox".into(),
                version: "1.0.0".into(),
                schema_version: SchemaVersion::ZERO,
                description: None,
                authors: vec![],
                repository: None,
                themes: vec![rel_path_buf("themes/gruvbox.json")],
                icon_themes: Vec::new(),
                lib: Default::default(),
                languages: Default::default(),
                grammars: BTreeMap::default(),
                language_servers: BTreeMap::default(),
                snippets: None,
                capabilities: Vec::new(),
                debug_adapters: Default::default(),
                debug_locators: Default::default(),
            }),
            dev: false,
        },
    );
    expected_index.themes.insert(
        "Gruvbox".into(),
        ExtensionIndexThemeEntry {
            extension: "zed-gruvbox".into(),
            path: "themes/gruvbox.json".into(),
        },
    );

    #[allow(clippy::let_underscore_future)]
    let _ = store.update(cx, |store, cx| store.reload(None, cx));

    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    store.read_with(cx, |store, _| {
        let index = &store.extension_index;

        for ((actual_key, actual_language), (expected_key, expected_language)) in
            index.languages.iter().zip(expected_index.languages.iter())
        {
            assert_eq!(actual_key, expected_key);
            assert_eq!(actual_language.grammar, expected_language.grammar);
            assert_eq!(actual_language.matcher, expected_language.matcher);
            assert_eq!(actual_language.hidden, expected_language.hidden);
        }

        assert_eq!(index.extensions, expected_index.extensions);
        assert_eq!(index.themes, expected_index.themes);

        assert_eq!(
            theme_registry.list_names(),
            [
                "Gruvbox",
                "Monokai Dark",
                "Monokai Light",
                "Monokai Pro Dark",
                "Monokai Pro Light",
                "One Dark",
            ]
        );
    });

    let prev_fs_metadata_call_count = fs.metadata_call_count();
    let prev_fs_read_dir_call_count = fs.read_dir_call_count();

    // Create new extension store, as if Zed were restarting.
    drop(store);
    let store = cx.new(|cx| {
        ExtensionStore::new(
            PathBuf::from("/the-extension-dir"),
            None,
            proxy,
            fs.clone(),
            http_client.clone(),
            http_client.clone(),
            node_runtime.clone(),
            cx,
        )
    });

    cx.executor().run_until_parked();
    store.read_with(cx, |store, _| {
        assert_eq!(store.extension_index.extensions, expected_index.extensions);
        assert_eq!(store.extension_index.themes, expected_index.themes);
        assert_eq!(
            store.extension_index.icon_themes,
            expected_index.icon_themes
        );

        for ((actual_key, actual_language), (expected_key, expected_language)) in store
            .extension_index
            .languages
            .iter()
            .zip(expected_index.languages.iter())
        {
            assert_eq!(actual_key, expected_key);
            assert_eq!(actual_language.grammar, expected_language.grammar);
            assert_eq!(actual_language.matcher, expected_language.matcher);
            assert_eq!(actual_language.hidden, expected_language.hidden);
        }
        assert_eq!(
            language_registry.language_names(),
            [
                LanguageName::new_static("C"),
                LanguageName::new_static("Plain Text"),
                LanguageName::new_static("Python"),
            ]
        );
        assert_eq!(
            language_registry.grammar_names(),
            ["c".into(), "python".into()]
        );

        // The on-disk manifest limits the number of FS calls that need to be made
        // on startup.
        assert_eq!(fs.read_dir_call_count(), prev_fs_read_dir_call_count);
        assert_eq!(fs.metadata_call_count(), prev_fs_metadata_call_count + 2);
    });
    store.update(cx, |store, cx| {
        store
            .uninstall_extension("zed-python".into(), cx)
            .detach_and_log_err(cx);
    });

    expected_index.extensions.remove("zed-python");
    expected_index.languages.remove("Python");
    expected_index.languages.remove("C");
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    store.read_with(cx, |store, _| {
        assert_eq!(store.extension_index.extensions, expected_index.extensions);
        assert_eq!(store.extension_index.themes, expected_index.themes);
        assert_eq!(
            store.extension_index.icon_themes,
            expected_index.icon_themes
        );

        for ((actual_key, actual_language), (expected_key, expected_language)) in store
            .extension_index
            .languages
            .iter()
            .zip(expected_index.languages.iter())
        {
            assert_eq!(actual_key, expected_key);
            assert_eq!(actual_language.grammar, expected_language.grammar);
            assert_eq!(actual_language.matcher, expected_language.matcher);
            assert_eq!(actual_language.hidden, expected_language.hidden);
        }

        assert_eq!(
            language_registry.language_names(),
            [LanguageName::new_static("Plain Text")]
        );
        assert_eq!(language_registry.grammar_names(), []);
    });
}

fn init_test(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let store = SettingsStore::test(cx);
        cx.set_global(store);
        release_channel::init(semver::Version::new(0, 0, 0), cx);
        extension::init(cx);
        theme_settings::init(theme::LoadThemes::JustBase, cx);
        gpui_tokio::init(cx);
    });
}

#[gpui::test]
async fn test_uninstalling_extension_restores_surviving_extensions_language(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    let proxy = Arc::new(ExtensionHostProxy::new());
    language_extension::init(LspAccess::Noop, proxy.clone(), language_registry.clone());

    insert_language_extension(&fs, "ext-a", "Shared", "shared-a").await;
    insert_language_extension(&fs, "ext-b", "Shared", "shared-b").await;

    let store = create_extension_store_with(fs.clone(), proxy, cx);
    assert_eq!(
        language_registry.language_name_for_extension("shared-b"),
        Some(LanguageName::new("Shared")),
        "the extension scanned last should own the language in the index"
    );

    fs.remove_dir(
        Path::new("/extensions/installed/ext-b"),
        RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .unwrap();
    store.update(cx, |store, cx| drop(store.reload(None, cx)));
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    assert_eq!(
        language_registry.language_name_for_extension("shared-a"),
        Some(LanguageName::new("Shared")),
        "uninstalling the owning extension should re-register the language from the surviving extension"
    );
    assert_eq!(
        language_registry.language_name_for_extension("shared-b"),
        None,
        "the uninstalled extension's language config should be gone"
    );
}

#[gpui::test]
async fn test_extension_cannot_shadow_language_registered_outside_extensions(
    cx: &mut TestAppContext,
) {
    init_test(cx);

    let fs = FakeFs::new(cx.executor());
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    let proxy = Arc::new(ExtensionHostProxy::new());
    language_extension::init(LspAccess::Noop, proxy.clone(), language_registry.clone());

    language_registry.register_test_language(LanguageConfig {
        name: LanguageName::new("Shared"),
        matcher: Arc::new(LanguageMatcher {
            path_suffixes: vec!["builtin".to_string()],
            ..LanguageMatcher::default()
        }),
        ..LanguageConfig::default()
    });

    let store = create_extension_store_with(fs.clone(), proxy, cx);

    insert_language_extension(&fs, "ext-a", "Shared", "shadowed").await;
    store.update(cx, |store, cx| drop(store.reload(None, cx)));
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    assert_eq!(
        language_registry.language_name_for_extension("builtin"),
        Some(LanguageName::new("Shared")),
        "an extension must not replace a language registered outside of extensions"
    );
    assert_eq!(
        language_registry.language_name_for_extension("shadowed"),
        None,
        "the shadowing extension's language config should not be registered"
    );

    fs.remove_dir(
        Path::new("/extensions/installed/ext-a"),
        RemoveOptions {
            recursive: true,
            ignore_if_not_exists: false,
        },
    )
    .await
    .unwrap();
    store.update(cx, |store, cx| drop(store.reload(None, cx)));
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    assert_eq!(
        language_registry.language_name_for_extension("builtin"),
        Some(LanguageName::new("Shared")),
        "uninstalling the shadowing extension must not remove the language it never registered"
    );
}

fn create_extension_store_with(
    fs: Arc<FakeFs>,
    proxy: Arc<ExtensionHostProxy>,
    cx: &mut TestAppContext,
) -> Entity<ExtensionStore> {
    let http_client = FakeHttpClient::with_200_response();
    let node_runtime = NodeRuntime::unavailable();

    let store = cx.new(|cx| {
        ExtensionStore::new(
            PathBuf::from("/extensions"),
            None,
            proxy,
            fs,
            http_client.clone(),
            http_client,
            node_runtime,
            cx,
        )
    });
    cx.run_until_parked();
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    store
}

async fn insert_language_extension(fs: &Arc<FakeFs>, id: &str, language: &str, suffix: &str) {
    fs.insert_tree(
        format!("/extensions/installed/{id}"),
        json!({
            "extension.toml": format!(
                "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\nschema_version = 1\nlanguages = [\"languages/lang\"]\n"
            ),
            "languages": {
                "lang": {
                    "config.toml": format!(
                        "name = \"{language}\"\npath_suffixes = [\"{suffix}\"]\n"
                    )
                }
            }
        }),
    )
    .await;
}

#[gpui::test]
async fn test_install_latest_extension_downloads_it_from_the_registry_and_loads_it(
    cx: &mut TestAppContext,
) {
    use async_compression::futures::bufread::GzipEncoder;
    use futures::{AsyncReadExt as _, io::BufReader};
    use http_client::Response;
    use std::sync::Mutex;

    init_test(cx);
    let fs = FakeFs::new(cx.executor());
    let language_registry = Arc::new(LanguageRegistry::test(cx.executor()));
    let proxy = Arc::new(ExtensionHostProxy::new());
    language_extension::init(LspAccess::Noop, proxy.clone(), language_registry.clone());

    let requested_urls = Arc::new(Mutex::new(Vec::new()));
    let http_client = FakeHttpClient::create({
        let requested_urls = requested_urls.clone();
        move |request| {
            let requested_urls = requested_urls.clone();
            async move {
                let uri = request.uri().to_string();
                requested_urls
                    .lock()
                    .expect("the request log is never poisoned")
                    .push(uri.clone());
                if !uri.starts_with("https://api.zed.dev/extensions/java/download?") {
                    return Ok(Response::builder().status(404).body("not found".into())?);
                }
                let files = [
                    (
                        "extension.toml",
                        "id = \"java\"\nname = \"Java\"\nversion = \"6.8.29\"\nschema_version = 1\nlanguages = [\"languages/java\"]\n",
                    ),
                    (
                        "languages/java/config.toml",
                        "name = \"Java\"\npath_suffixes = [\"java\"]\n",
                    ),
                ];
                let mut tar_bytes = Vec::<u8>::new();
                let mut archive = async_tar::Builder::new(&mut tar_bytes);
                for (path, contents) in files {
                    let mut header = async_tar::Header::new_gnu();
                    header.set_size(contents.len() as u64);
                    header.set_mode(0o644);
                    header.set_cksum();
                    archive
                        .append_data(&mut header, path, contents.as_bytes())
                        .await?;
                }
                archive.into_inner().await?;
                let mut gzipped_bytes = Vec::new();
                GzipEncoder::new(BufReader::new(tar_bytes.as_slice()))
                    .read_to_end(&mut gzipped_bytes)
                    .await?;
                Ok(Response::new(gzipped_bytes.into()))
            }
        }
    });
    let store = cx.new(|cx| {
        ExtensionStore::new(
            PathBuf::from("/extensions"),
            None,
            proxy,
            fs.clone(),
            http_client.clone(),
            http_client,
            NodeRuntime::unavailable(),
            cx,
        )
    });
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    store.update(cx, |store, cx| {
        store
            .install_latest_extension(Arc::from("java"), cx)
            .detach_and_log_err(cx)
    });
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION);
    cx.run_until_parked();

    let requested_urls = requested_urls
        .lock()
        .expect("the request log is never poisoned")
        .clone();
    assert_eq!(requested_urls.len(), 1, "{requested_urls:?}");
    assert!(
        requested_urls[0].contains("min_schema_version=0")
            && requested_urls[0].contains("max_schema_version=1")
            && requested_urls[0].contains("max_wasm_api_version="),
        "the registry picks the newest version this build can load: {}",
        requested_urls[0]
    );
    store.read_with(cx, |store, _| {
        assert!(store.installed_extensions().contains_key("java"));
        assert!(store.outstanding_operations().is_empty());
    });
    assert_eq!(
        language_registry.language_name_for_extension("java"),
        Some(LanguageName::new("Java"))
    );
    assert!(
        !fs.is_dir(Path::new("/extensions/staging/java")).await,
        "the staged copy is moved into place"
    );
}

#[gpui::test]
async fn test_snippets_follow_their_extension(cx: &mut TestAppContext) {
    init_test(cx);
    let (registry, proxy) = cx.update(|cx| {
        snippet_provider::init(cx);
        (
            snippet_provider::SnippetRegistry::global(cx),
            ExtensionHostProxy::default_global(cx),
        )
    });
    let fs = FakeFs::new(cx.executor());
    for (id, body) in [("ext-a", "old"), ("ext-b", "other")] {
        fs.insert_tree(
            format!("/extensions/installed/{id}"),
            json!({
                "extension.toml": format!(
                    "id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\nschema_version = 1\nsnippets = \"ruby.json\"\n"
                ),
                "ruby.json": json!({ "Snippet": { "body": body } }).to_string(),
            }),
        )
        .await;
    }
    let offered = || {
        let mut bodies = registry
            .get_snippets(&Some("ruby".into()))
            .iter()
            .map(|snippet| snippet.body.clone())
            .collect::<Vec<_>>();
        bodies.sort();
        bodies
    };

    let store = create_extension_store_with(fs.clone(), proxy, cx);
    assert_eq!(offered(), ["old", "other"]);

    fs.insert_file(
        "/extensions/installed/ext-a/ruby.json",
        json!({ "Snippet": { "body": "new" } })
            .to_string()
            .into_bytes(),
    )
    .await;
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(offered(), ["new", "other"], "after an update");

    let uninstall = store.update(cx, |store, cx| {
        store.uninstall_extension("ext-a".into(), cx)
    });
    cx.executor().advance_clock(RELOAD_DEBOUNCE_DURATION * 2);
    uninstall.await.unwrap();
    assert_eq!(offered(), ["other"], "after uninstalling");
}
