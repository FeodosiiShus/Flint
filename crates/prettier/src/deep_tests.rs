use std::path::PathBuf;
use std::sync::Arc;

use collections::{HashMap, HashSet};
use fs::FakeFs;
use language::language_settings::PrettierSettings;
use language::{Language, LanguageConfig, LanguageMatcher};
use serde_json::json;

use super::*;

fn language(parser: Option<&str>, suffixes: &[&str]) -> Arc<Language> {
    Arc::new(Language::new(
        LanguageConfig {
            name: "Test".into(),
            prettier_parser_name: parser.map(str::to_owned),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: suffixes.iter().map(|suffix| suffix.to_string()).collect(),
                ..Default::default()
            }),
            ..Default::default()
        },
        None,
    ))
}

fn map_of<const N: usize>(
    entries: [(&str, serde_json::Value); N],
) -> HashMap<String, serde_json::Value> {
    let mut map = HashMap::default();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    map
}

fn path_set<const N: usize>(paths: [PathBuf; N]) -> HashSet<PathBuf> {
    let mut set = HashSet::default();
    for path in paths {
        set.insert(path);
    }
    set
}

fn settings(parser: Option<&str>) -> PrettierSettings {
    PrettierSettings {
        allowed: true,
        parser: parser.map(str::to_owned),
        plugins: HashSet::default(),
        options: HashMap::default(),
    }
}

macro_rules! parser_case {
    ($name:ident, $path:expr, $language:expr, $parser:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let language = $language;
            let settings = settings($parser);
            assert_eq!(
                prettier_parser_name($path, language.as_deref(), &settings).unwrap(),
                $expected
            );
        }
    };
}

parser_case!(
    parser_uses_language_parser_without_path,
    None,
    Some(language(Some("typescript"), &["ts"])),
    None,
    Some("typescript".to_owned())
);

parser_case!(
    parser_prefers_settings_override_without_path,
    None,
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_uses_settings_without_language,
    None,
    None::<Arc<Language>>,
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_with_matching_extension_uses_settings_override,
    Some(Path::new("/project/src/index.ts")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_with_matching_extension_without_override_is_none,
    Some(Path::new("/project/src/index.ts")),
    Some(language(Some("typescript"), &["ts"])),
    None,
    None
);

parser_case!(
    parser_path_with_unmatched_extension_uses_language_parser,
    Some(Path::new("/project/src/component.tsx")),
    Some(language(Some("typescript"), &["ts"])),
    None,
    Some("typescript".to_owned())
);

parser_case!(
    parser_path_with_unmatched_extension_prefers_language_over_override,
    Some(Path::new("/project/src/component.tsx")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("typescript".to_owned())
);

parser_case!(
    parser_path_with_matching_extension_uses_override,
    Some(Path::new("/project/src/index.js")),
    Some(language(Some("espree"), &["js"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_without_language_uses_settings_override,
    Some(Path::new("/project/src/index.ts")),
    None::<Arc<Language>>,
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_without_language_and_without_override_is_none,
    Some(Path::new("/project/src/index.ts")),
    None::<Arc<Language>>,
    None,
    None
);

parser_case!(
    parser_path_extension_match_is_case_sensitive,
    Some(Path::new("/project/src/index.JS")),
    Some(language(Some("espree"), &["js"])),
    Some("babel"),
    Some("espree".to_owned())
);

parser_case!(
    parser_path_without_extension_uses_settings_override,
    Some(Path::new("/project/src/Makefile")),
    Some(language(Some("espree"), &["js"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_without_extension_and_without_override_is_none,
    Some(Path::new("/project/src/Makefile")),
    Some(language(Some("espree"), &["js"])),
    None,
    None
);

parser_case!(
    parser_path_with_dotted_directory_and_matching_name_extension,
    Some(Path::new("/project/archive.js/file.ts")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_with_compound_extension_matches_last_suffix,
    Some(Path::new("/project/src/index.d.ts")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_path_with_compound_extension_uses_language_when_suffixes_only_include_dts,
    Some(Path::new("/project/src/index.d.ts")),
    Some(language(Some("typescript"), &["d.ts"])),
    Some("babel"),
    Some("typescript".to_owned())
);

parser_case!(
    parser_path_with_matching_suffix_and_no_parsers_returns_none,
    Some(Path::new("/project/src/index.md")),
    Some(language(None, &["md"])),
    None,
    None
);

parser_case!(
    parser_path_with_unmatched_suffix_and_no_parsers_returns_none,
    Some(Path::new("/project/src/index.mdx")),
    Some(language(None, &["md"])),
    None,
    None
);

parser_case!(
    parser_no_path_language_without_parser_falls_back_to_settings,
    None,
    Some(language(None, &["md"])),
    Some("markdown"),
    Some("markdown".to_owned())
);

parser_case!(
    parser_multiple_suffixes_match_second_suffix,
    Some(Path::new("/project/src/index.mjs")),
    Some(language(Some("espree"), &["js", "mjs"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_multiple_suffixes_unmatched_uses_language,
    Some(Path::new("/project/src/index.cjs")),
    Some(language(Some("espree"), &["js", "mjs"])),
    Some("babel"),
    Some("espree".to_owned())
);

parser_case!(
    parser_relative_path_matching_extension,
    Some(Path::new("index.ts")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("babel".to_owned())
);

parser_case!(
    parser_relative_path_unmatched_extension,
    Some(Path::new("index.tsx")),
    Some(language(Some("typescript"), &["ts"])),
    Some("babel"),
    Some("typescript".to_owned())
);

#[test]
fn parser_no_path_with_no_parsers_is_error() {
    let result = prettier_parser_name(
        None,
        Some(language(None, &["md"]).as_ref()),
        &settings(None),
    );
    assert!(result.is_err());
}

#[test]
fn parser_no_path_with_no_language_is_error() {
    let result = prettier_parser_name(None, None, &settings(None));
    assert!(result.is_err());
}

#[test]
fn parser_no_path_error_mentions_unsaved_file() {
    let error = prettier_parser_name(None, None, &settings(None))
        .unwrap_err()
        .to_string();
    assert!(error.contains("unsaved file"));
}

#[test]
fn format_options_serialize_camel_case_fields() {
    let options = FormatOptions {
        plugins: vec![PathBuf::from("/plugins/tailwind")],
        parser: Some("typescript".into()),
        path: Some(PathBuf::from("/project/src/index.ts")),
        prettier_options: Some(map_of([("semi", json!(false))])),
        ignore_path: Some(PathBuf::from("/project/.prettierignore")),
        range_start: Some(2),
        range_end: Some(8),
    };
    assert_eq!(
        serde_json::to_value(&options).unwrap(),
        json!({
            "plugins": ["/plugins/tailwind"],
            "parser": "typescript",
            "filepath": "/project/src/index.ts",
            "prettierOptions": {"semi": false},
            "ignorePath": "/project/.prettierignore",
            "rangeStart": 2,
            "rangeEnd": 8
        })
    );
}

#[test]
fn format_options_skip_range_fields_when_none() {
    let options = FormatOptions::default();
    let value = serde_json::to_value(&options).unwrap();
    assert!(value.get("rangeStart").is_none());
    assert!(value.get("rangeEnd").is_none());
}

#[test]
fn format_options_skip_only_missing_range_end() {
    let options = FormatOptions {
        range_start: Some(4),
        ..Default::default()
    };
    let value = serde_json::to_value(&options).unwrap();
    assert_eq!(value["rangeStart"], 4);
    assert!(value.get("rangeEnd").is_none());
}

#[test]
fn format_options_skip_only_missing_range_start() {
    let options = FormatOptions {
        range_end: Some(12),
        ..Default::default()
    };
    let value = serde_json::to_value(&options).unwrap();
    assert!(value.get("rangeStart").is_none());
    assert_eq!(value["rangeEnd"], 12);
}

#[test]
fn format_options_serialize_defaults_as_null_and_empty_plugins() {
    let value = serde_json::to_value(FormatOptions::default()).unwrap();
    assert_eq!(value["plugins"], json!([]));
    assert_eq!(value["parser"], json!(null));
    assert_eq!(value["filepath"], json!(null));
    assert_eq!(value["prettierOptions"], json!(null));
    assert_eq!(value["ignorePath"], json!(null));
}

#[test]
fn format_options_deserialize_from_camel_case() {
    let options: FormatOptions = serde_json::from_value(json!({
        "plugins": ["/p/one"],
        "parser": "babel",
        "filepath": "/project/a.js",
        "prettierOptions": {"printWidth": 100},
        "ignorePath": "/project/.prettierignore",
        "rangeStart": 1,
        "rangeEnd": 3
    }))
    .unwrap();
    assert_eq!(options.plugins, vec![PathBuf::from("/p/one")]);
    assert_eq!(options.parser.as_deref(), Some("babel"));
    assert_eq!(options.path, Some(PathBuf::from("/project/a.js")));
    assert_eq!(options.prettier_options.unwrap()["printWidth"], 100);
    assert_eq!(
        options.ignore_path,
        Some(PathBuf::from("/project/.prettierignore"))
    );
    assert_eq!(options.range_start, Some(1));
    assert_eq!(options.range_end, Some(3));
}

#[test]
fn format_options_round_trip_preserves_values() {
    let options = FormatOptions {
        plugins: vec![PathBuf::from("/a"), PathBuf::from("/b")],
        parser: Some("css".into()),
        path: None,
        prettier_options: Some(map_of([("tabWidth", json!(4))])),
        ignore_path: None,
        range_start: Some(0),
        range_end: Some(20),
    };
    let serialized = serde_json::to_string(&options).unwrap();
    let decoded: FormatOptions = serde_json::from_str(&serialized).unwrap();
    assert_eq!(decoded, options);
}

#[test]
fn format_params_serialize_nested_options_and_text() {
    let params = FormatParams {
        text: "const x=1".into(),
        options: FormatOptions {
            parser: Some("babel".into()),
            ..Default::default()
        },
    };
    let value = serde_json::to_value(&params).unwrap();
    assert_eq!(value["text"], "const x=1");
    assert_eq!(value["options"]["parser"], "babel");
}

#[test]
fn format_params_round_trip_preserves_values() {
    let params = FormatParams {
        text: "fn main() {}\n".into(),
        options: FormatOptions {
            plugins: vec![PathBuf::from("/plugin")],
            parser: Some("rust".into()),
            path: Some(PathBuf::from("/project/main.rs")),
            prettier_options: Some(map_of([("useTabs", json!(true))])),
            ignore_path: None,
            range_start: None,
            range_end: Some(9),
        },
    };
    let text = serde_json::to_string(&params).unwrap();
    assert_eq!(serde_json::from_str::<FormatParams>(&text).unwrap(), params);
}

#[test]
fn format_result_round_trip_preserves_text() {
    let result = FormatResult {
        text: "formatted\n".into(),
    };
    let serialized = serde_json::to_value(&result).unwrap();
    assert_eq!(serialized, json!({"text": "formatted\n"}));
    assert_eq!(
        serde_json::from_value::<FormatResult>(serialized).unwrap(),
        result
    );
}

#[test]
fn format_request_method_is_prettier_format() {
    assert_eq!(<Format as lsp::request::Request>::METHOD, "prettier/format");
}

#[test]
fn clear_cache_request_method_is_prettier_clear_cache() {
    assert_eq!(
        <ClearCache as lsp::request::Request>::METHOD,
        "prettier/clear_cache"
    );
}

#[test]
fn prettier_config_file_names_are_nonempty_and_unique() {
    let names = Prettier::CONFIG_FILE_NAMES;
    assert!(!names.is_empty());
    let unique: HashSet<_> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len());
    assert!(names.iter().all(|name| !name.is_empty()));
}

#[test]
fn prettier_config_file_names_include_rc_and_package_json() {
    let names = Prettier::CONFIG_FILE_NAMES;
    for expected in [
        ".prettierrc",
        ".prettierrc.json",
        "package.json",
        "prettier.config.js",
        ".prettierignore",
    ] {
        assert!(names.contains(&expected), "missing {expected}");
    }
}

#[test]
fn prettier_server_script_is_embedded() {
    assert!(PRETTIER_SERVER_JS.contains("prettier"));
    assert!(PRETTIER_SERVER_JS.len() > 100);
}

#[test]
fn prettier_server_file_constant_matches_name() {
    assert_eq!(PRETTIER_SERVER_FILE, "prettier_server.js");
}

#[test]
fn prettier_format_suffix_mentions_test_prettier() {
    assert!(FORMAT_SUFFIX.contains("test prettier"));
    assert!(RANGE_FORMAT_SUFFIX.contains("test prettier"));
}

#[gpui::test]
async fn read_package_json_reads_object(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root/project",
        json!({"package.json": r#"{"name":"demo","workspaces":["packages/*"]}"#}),
    )
    .await;
    let contents = read_package_json(fs.as_ref(), Path::new("/root/project"))
        .await
        .unwrap()
        .expect("package.json should be read");
    assert_eq!(contents["name"], "demo");
    assert_eq!(contents["workspaces"], json!(["packages/*"]));
}

#[gpui::test]
async fn read_package_json_missing_file_returns_none(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"src": {"index.js": ""}}))
        .await;
    assert_eq!(
        read_package_json(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap(),
        None
    );
}

#[gpui::test]
async fn read_package_json_directory_returns_none(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"package.json": {"nested.js": ""}}))
        .await;
    assert_eq!(
        read_package_json(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap(),
        None
    );
}

#[gpui::test]
async fn read_package_json_invalid_json_is_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"package.json": "{invalid"}))
        .await;
    assert!(
        read_package_json(fs.as_ref(), Path::new("/root/project"))
            .await
            .is_err()
    );
}

#[gpui::test]
async fn read_package_json_empty_object_is_empty_map(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"package.json": "{}"}))
        .await;
    assert!(
        read_package_json(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
}

#[gpui::test]
async fn read_package_json_missing_parent_returns_none(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({"project": {}})).await;
    assert_eq!(
        read_package_json(fs.as_ref(), Path::new("/root/missing"))
            .await
            .unwrap(),
        None
    );
}

#[gpui::test]
async fn has_prettier_in_node_modules_when_directory_exists(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root/project",
        json!({"node_modules": {"prettier": {"index.js": ""}}}),
    )
    .await;
    assert!(
        has_prettier_in_node_modules(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap()
    );
}

#[gpui::test]
async fn has_prettier_in_node_modules_when_package_is_file(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root/project",
        json!({"node_modules": {"prettier": "not a directory"}}),
    )
    .await;
    assert!(
        !has_prettier_in_node_modules(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap()
    );
}

#[gpui::test]
async fn has_prettier_in_node_modules_when_missing(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"node_modules": {"other": {}}}))
        .await;
    assert!(
        !has_prettier_in_node_modules(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap()
    );
}

#[gpui::test]
async fn has_prettier_in_node_modules_when_node_modules_missing(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root/project", json!({"src": {"index.js": ""}}))
        .await;
    assert!(
        !has_prettier_in_node_modules(fs.as_ref(), Path::new("/root/project"))
            .await
            .unwrap()
    );
}

macro_rules! locate_case {
    ($name:ident, $tree:tt, $from:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            assert_eq!(
                Prettier::locate_prettier_installation(
                    fs.as_ref(),
                    &HashSet::default(),
                    Path::new($from)
                )
                .await
                .unwrap(),
                ControlFlow::Continue($expected)
            );
        }
    };
}

macro_rules! locate_cached_case {
    ($name:ident, $tree:tt, $cached:expr, $from:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            let cached: HashSet<PathBuf> = $cached;
            assert_eq!(
                Prettier::locate_prettier_installation(fs.as_ref(), &cached, Path::new($from))
                    .await
                    .unwrap(),
                ControlFlow::Continue($expected)
            );
        }
    };
}

macro_rules! locate_break_case {
    ($name:ident, $tree:tt, $cached:expr, $from:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            let cached: HashSet<PathBuf> = $cached;
            assert_eq!(
                Prettier::locate_prettier_installation(fs.as_ref(), &cached, Path::new($from))
                    .await
                    .unwrap(),
                ControlFlow::Break(())
            );
        }
    };
}

locate_case!(
    locate_nothing_returns_none,
    {"project": {"src": {"index.js": ""}, "package.json": "{}"}},
    "/root/project/src/index.js",
    None
);

locate_case!(
    locate_node_modules_prettier_in_project,
    {"project": {"src": {"index.js": ""}, "node_modules": {"prettier": {"index.js": ""}}, "package.json": "{}"}},
    "/root/project/src/index.js",
    Some(PathBuf::from("/root/project"))
);

locate_case!(
    locate_node_modules_prettier_in_ancestor,
    {"work": {"project": {"src": {"index.js": ""}, "package.json": "{}"}, "node_modules": {"prettier": {"index.js": ""}}, "package.json": "{}"}},
    "/root/work/project/src/index.js",
    Some(PathBuf::from("/root/work"))
);

locate_case!(
    locate_node_modules_prettier_directly_in_directory,
    {"project": {"node_modules": {"prettier": {"index.js": ""}}, "package.json": "{}"}},
    "/root/project",
    Some(PathBuf::from("/root/project"))
);

locate_case!(
    locate_node_modules_prettier_from_file_in_directory,
    {"project": {"index.js": "", "node_modules": {"prettier": {"index.js": ""}}, "package.json": "{}"}},
    "/root/project/index.js",
    Some(PathBuf::from("/root/project"))
);

locate_case!(
    locate_node_modules_requires_package_json,
    {"project": {"src": {"index.js": ""}, "node_modules": {"prettier": {"index.js": ""}}}},
    "/root/project/src/index.js",
    None
);

locate_case!(
    locate_package_json_without_node_modules_prettier_returns_none,
    {"project": {"src": {"index.js": ""}, "node_modules": {"other": {}}, "package.json": r#"{"devDependencies":{"prettier":"3.0.0"}}"#}},
    "/root/project/src/index.js",
    None
);

locate_case!(
    locate_workspace_glob_finds_root_prettier,
    {"monorepo": {
        "node_modules": {"prettier": {"index.js": ""}},
        "package.json": r#"{"workspaces":["packages/*"]}"#,
        "packages": {"web": {"src": {"index.tsx": ""}, "package.json": "{}"}}
    }},
    "/root/monorepo/packages/web/src/index.tsx",
    Some(PathBuf::from("/root/monorepo"))
);

locate_case!(
    locate_workspace_exact_match_finds_root_prettier,
    {"monorepo": {
        "node_modules": {"prettier": {"index.js": ""}},
        "package.json": r#"{"workspaces":["packages/web"]}"#,
        "packages": {"web": {"src": {"index.tsx": ""}, "package.json": "{}"}}
    }},
    "/root/monorepo/packages/web/src/index.tsx",
    Some(PathBuf::from("/root/monorepo"))
);

locate_case!(
    locate_workspace_non_matching_globs_returns_none,
    {"monorepo": {
        "package.json": r#"{"workspaces":["other/*"]}"#,
        "packages": {"web": {"src": {"index.tsx": ""}, "package.json": "{}"}}
    }},
    "/root/monorepo/packages/web/src/index.tsx",
    None
);

locate_case!(
    locate_workspace_non_string_entries_are_skipped,
    {"monorepo": {
        "node_modules": {"prettier": {"index.js": ""}},
        "package.json": r#"{"workspaces":[42,"packages/*"]}"#,
        "packages": {"web": {"package.json": "{}", "index.ts": ""}}
    }},
    "/root/monorepo/packages/web/index.ts",
    Some(PathBuf::from("/root/monorepo"))
);

locate_case!(
    locate_package_json_directory_is_ignored,
    {"project": {"node_modules": {"prettier": {"index.js": ""}}, "package.json": {"file": ""}, "index.ts": ""}},
    "/root/project/index.ts",
    None
);

locate_case!(
    locate_deeper_node_modules_without_package_json_is_ignored,
    {"work": {"node_modules": {"prettier": {"index.js": ""}}, "project": {"package.json": "{}", "index.js": ""}}},
    "/root/work/project/index.js",
    None
);

locate_cached_case!(
    locate_cached_directory_is_returned,
    {"work": {"project": {"src": {"index.js": ""}}}},
    path_set([PathBuf::from("/root/work/project")]),
    "/root/work/project/src/index.js",
    Some(PathBuf::from("/root/work/project"))
);

locate_cached_case!(
    locate_cached_ancestor_is_returned,
    {"work": {"project": {"src": {"index.js": ""}}}},
    path_set([PathBuf::from("/root/work")]),
    "/root/work/project/src/index.js",
    Some(PathBuf::from("/root/work"))
);

locate_cached_case!(
    locate_cached_nearest_ancestor_wins,
    {"work": {"project": {"src": {"index.js": ""}}}},
    path_set([PathBuf::from("/root/work"), PathBuf::from("/root/work/project")]),
    "/root/work/project/src/index.js",
    Some(PathBuf::from("/root/work/project"))
);

locate_cached_case!(
    locate_cached_prefers_ancestor_when_project_has_no_cache_entry,
    {"work": {"project": {"index.js": ""}}},
    path_set([PathBuf::from("/root/work")]),
    "/root/work/project/index.js",
    Some(PathBuf::from("/root/work"))
);

locate_break_case!(
    locate_inside_node_modules_is_skipped,
    {"project": {"node_modules": {"pkg": {"index.js": ""}}, "package.json": "{}"}},
    HashSet::default(),
    "/root/project/node_modules/pkg/index.js"
);

locate_break_case!(
    locate_inside_node_modules_ignores_cache,
    {"project": {"node_modules": {"pkg": {"index.js": ""}}, "package.json": "{}"}},
    path_set([PathBuf::from("/root"), PathBuf::from("/root/project")]),
    "/root/project/node_modules/pkg/index.js"
);

#[gpui::test]
async fn locate_workspace_missing_prettier_reports_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root",
        json!({
            "monorepo": {
                "package.json": r#"{"workspaces":["packages/*"]}"#,
                "packages": {"web": {"package.json": "{}", "index.ts": ""}}
            }
        }),
    )
    .await;
    let error = Prettier::locate_prettier_installation(
        fs.as_ref(),
        &HashSet::default(),
        Path::new("/root/monorepo/packages/web/index.ts"),
    )
    .await
    .expect_err("workspace root without prettier should be an error");
    let message = error.to_string();
    assert!(message.contains("workspace root"));
    assert!(message.contains("/root/monorepo/packages/web"));
    assert!(message.contains("/root/monorepo"));
}

#[gpui::test]
async fn locate_invalid_package_json_returns_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root/project",
        json!({"package.json": "{not valid", "index.js": ""}),
    )
    .await;
    assert!(
        Prettier::locate_prettier_installation(
            fs.as_ref(),
            &HashSet::default(),
            Path::new("/root/project/index.js"),
        )
        .await
        .is_err()
    );
}

#[gpui::test]
async fn locate_from_missing_path_returns_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({"project": {}})).await;
    assert!(
        Prettier::locate_prettier_installation(
            fs.as_ref(),
            &HashSet::default(),
            Path::new("/root/missing/file.js"),
        )
        .await
        .is_err()
    );
}

macro_rules! ignore_case {
    ($name:ident, $tree:tt, $from:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            assert_eq!(
                Prettier::locate_prettier_ignore(
                    fs.as_ref(),
                    &HashSet::default(),
                    Path::new($from)
                )
                .await
                .unwrap(),
                ControlFlow::Continue($expected)
            );
        }
    };
}

macro_rules! ignore_cached_case {
    ($name:ident, $tree:tt, $cached:expr, $from:expr, $expected:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            let cached: HashSet<PathBuf> = $cached;
            assert_eq!(
                Prettier::locate_prettier_ignore(fs.as_ref(), &cached, Path::new($from))
                    .await
                    .unwrap(),
                ControlFlow::Continue($expected)
            );
        }
    };
}

macro_rules! ignore_break_case {
    ($name:ident, $tree:tt, $cached:expr, $from:expr) => {
        #[gpui::test]
        async fn $name(cx: &mut gpui::TestAppContext) {
            let fs = FakeFs::new(cx.executor());
            fs.insert_tree("/root", json!($tree)).await;
            let cached: HashSet<PathBuf> = $cached;
            assert_eq!(
                Prettier::locate_prettier_ignore(fs.as_ref(), &cached, Path::new($from))
                    .await
                    .unwrap(),
                ControlFlow::Break(())
            );
        }
    };
}

ignore_case!(
    ignore_missing_returns_none,
    {"project": {"index.js": "", "package.json": "{}"}},
    "/root/project/index.js",
    None
);

ignore_case!(
    ignore_in_project_root_is_found,
    {"project": {"src": {"index.js": ""}, ".prettierignore": "ignored.js", "package.json": "{}"}},
    "/root/project/src/index.js",
    Some(PathBuf::from("/root/project"))
);

ignore_case!(
    ignore_in_closest_package_wins,
    {"monorepo": {
        ".prettierignore": "root-ignored.js",
        "package.json": "{}",
        "packages": {"web": {".prettierignore": "child-ignored.js", "package.json": "{}", "src": {"index.js": ""}}}
    }},
    "/root/monorepo/packages/web/src/index.js",
    Some(PathBuf::from("/root/monorepo/packages/web"))
);

ignore_case!(
    ignore_in_ancestor_package_is_found,
    {"work": {".prettierignore": "ignored.js", "package.json": "{}", "project": {"index.js": ""}}},
    "/root/work/project/index.js",
    Some(PathBuf::from("/root/work"))
);

ignore_case!(
    ignore_requires_package_json_at_directory,
    {"work": {".prettierignore": "ignored.js", "project": {"index.js": ""}}},
    "/root/work/project/index.js",
    None
);

ignore_case!(
    ignore_directory_is_not_a_file,
    {"project": {".prettierignore": {"nested": ""}, "package.json": "{}", "index.js": ""}},
    "/root/project/index.js",
    None
);

ignore_case!(
    ignore_found_from_directory_path,
    {"project": {".prettierignore": "x", "package.json": "{}"}},
    "/root/project",
    Some(PathBuf::from("/root/project"))
);

ignore_case!(
    ignore_found_from_file_in_same_directory,
    {"project": {".prettierignore": "x", "package.json": "{}", "index.js": ""}},
    "/root/project/index.js",
    Some(PathBuf::from("/root/project"))
);

ignore_case!(
    ignore_workspace_root_file_found_for_child_package,
    {"monorepo": {
        ".prettierignore": "ignored.js",
        "package.json": r#"{"workspaces":["packages/*"]}"#,
        "packages": {"web": {"package.json": "{}", "src": {"index.js": ""}}}
    }},
    "/root/monorepo/packages/web/src/index.js",
    Some(PathBuf::from("/root/monorepo"))
);

ignore_case!(
    ignore_root_file_found_regardless_of_workspace_match,
    {"monorepo": {
        ".prettierignore": "ignored.js",
        "package.json": r#"{"workspaces":["apps/*"]}"#,
        "packages": {"web": {"package.json": "{}", "src": {"index.js": ""}}}
    }},
    "/root/monorepo/packages/web/src/index.js",
    Some(PathBuf::from("/root/monorepo"))
);

ignore_case!(
    ignore_workspace_non_string_entries_are_skipped,
    {"monorepo": {
        ".prettierignore": "ignored.js",
        "package.json": r#"{"workspaces":[true,"packages/*"]}"#,
        "packages": {"web": {"package.json": "{}", "src": {"index.js": ""}}}
    }},
    "/root/monorepo/packages/web/src/index.js",
    Some(PathBuf::from("/root/monorepo"))
);

ignore_case!(
    ignore_workspace_exact_path_matches,
    {"monorepo": {
        ".prettierignore": "ignored.js",
        "package.json": r#"{"workspaces":["packages/web"]}"#,
        "packages": {"web": {"package.json": "{}", "index.js": ""}}
    }},
    "/root/monorepo/packages/web/index.js",
    Some(PathBuf::from("/root/monorepo"))
);

ignore_cached_case!(
    ignore_cached_path_is_returned,
    {"project": {"index.js": ""}},
    path_set([PathBuf::from("/root/project")]),
    "/root/project/index.js",
    Some(PathBuf::from("/root/project"))
);

ignore_cached_case!(
    ignore_cached_ancestor_is_returned,
    {"work": {"project": {"index.js": ""}}},
    path_set([PathBuf::from("/root/work")]),
    "/root/work/project/index.js",
    Some(PathBuf::from("/root/work"))
);

ignore_cached_case!(
    ignore_cached_closest_wins,
    {"work": {"project": {"index.js": ""}}},
    path_set([PathBuf::from("/root/work"), PathBuf::from("/root/work/project")]),
    "/root/work/project/index.js",
    Some(PathBuf::from("/root/work/project"))
);

ignore_break_case!(
    ignore_inside_node_modules_is_skipped,
    {"project": {"node_modules": {"pkg": {"index.js": ""}}, "package.json": "{}"}},
    HashSet::default(),
    "/root/project/node_modules/pkg/index.js"
);

ignore_break_case!(
    ignore_inside_node_modules_ignores_cache,
    {"project": {"node_modules": {"pkg": {"index.js": ""}}, "package.json": "{}"}},
    path_set([PathBuf::from("/root"), PathBuf::from("/root/project")]),
    "/root/project/node_modules/pkg/index.js"
);

#[gpui::test]
async fn ignore_invalid_package_json_returns_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree(
        "/root/project",
        json!({"package.json": "{broken", "index.js": ""}),
    )
    .await;
    assert!(
        Prettier::locate_prettier_ignore(
            fs.as_ref(),
            &HashSet::default(),
            Path::new("/root/project/index.js"),
        )
        .await
        .is_err()
    );
}

#[gpui::test]
async fn ignore_from_missing_path_returns_error(cx: &mut gpui::TestAppContext) {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", json!({"project": {}})).await;
    assert!(
        Prettier::locate_prettier_ignore(
            fs.as_ref(),
            &HashSet::default(),
            Path::new("/root/missing/file.js"),
        )
        .await
        .is_err()
    );
}
