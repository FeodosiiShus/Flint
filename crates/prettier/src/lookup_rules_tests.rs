use std::path::PathBuf;
use std::sync::Arc;

use fs::FakeFs;
use language::language_settings::PrettierSettings;
use language::{Language, LanguageConfig, LanguageMatcher};
use serde_json::json;

use super::*;

fn typescript() -> Arc<Language> {
    Arc::new(Language::new(
        LanguageConfig {
            name: "TypeScript".into(),
            prettier_parser_name: Some("typescript".into()),
            matcher: Arc::new(LanguageMatcher {
                path_suffixes: vec!["ts".into()],
                ..Default::default()
            }),
            ..Default::default()
        },
        None,
    ))
}

#[test]
fn the_parser_comes_from_the_settings_or_from_the_language() {
    let typescript = Some(typescript());
    let cases = [
        (None, typescript.clone(), None, Some("typescript")),
        (None, typescript.clone(), Some("babel"), Some("babel")),
        (None, None, Some("babel"), Some("babel")),
        // A file of the language is left to prettier, unless the settings name a parser.
        (Some("a.ts"), typescript.clone(), None, None),
        (
            Some("a.ts"),
            typescript.clone(),
            Some("babel"),
            Some("babel"),
        ),
        // Prettier would not recognize a foreign extension.
        (
            Some("a.tsx"),
            typescript.clone(),
            Some("babel"),
            Some("typescript"),
        ),
        (
            Some("Makefile"),
            typescript.clone(),
            Some("babel"),
            Some("babel"),
        ),
        (Some("a.ts"), None, Some("babel"), Some("babel")),
    ];
    for (path, language, parser, expected) in cases {
        let settings = PrettierSettings {
            allowed: true,
            parser: parser.map(str::to_owned),
            plugins: HashSet::default(),
            options: HashMap::default(),
        };
        let found = prettier_parser_name(path.map(Path::new), language.as_deref(), &settings);
        assert_eq!(
            found.ok(),
            Some(expected.map(str::to_owned)),
            "{path:?} {parser:?}"
        );
    }

    let settings = PrettierSettings {
        allowed: true,
        parser: None,
        plugins: HashSet::default(),
        options: HashMap::default(),
    };
    let error = prettier_parser_name(None, None, &settings).map_err(|error| error.to_string());
    assert!(
        matches!(&error, Err(message) if message.contains("unsaved file")),
        "{error:?}"
    );
}

#[test]
fn the_format_options_use_the_names_the_prettier_server_reads() {
    let options = FormatOptions {
        plugins: vec![PathBuf::from("/plugin")],
        parser: Some("babel".into()),
        path: Some(PathBuf::from("/a.ts")),
        prettier_options: Some(HashMap::default()),
        ignore_path: Some(PathBuf::from("/.prettierignore")),
        range_start: Some(2),
        range_end: Some(8),
    };
    assert_eq!(
        serde_json::to_value(&options).ok(),
        Some(json!({
            "plugins": ["/plugin"],
            "parser": "babel",
            "filepath": "/a.ts",
            "prettierOptions": {},
            "ignorePath": "/.prettierignore",
            "rangeStart": 2,
            "rangeEnd": 8
        }))
    );
    let whole_file = serde_json::to_string(&FormatOptions::default());
    assert!(matches!(&whole_file, Ok(text) if !text.contains("range")));
}

/// The directory that a lookup starting at `from` finds, or an error.
async fn found_in(
    tree: serde_json::Value,
    from: &str,
    ignore_file: bool,
    cx: &mut gpui::TestAppContext,
) -> anyhow::Result<ControlFlow<(), Option<PathBuf>>> {
    let fs = FakeFs::new(cx.executor());
    fs.insert_tree("/root", tree).await;
    let cached = HashSet::default();
    if ignore_file {
        Prettier::locate_prettier_ignore(fs.as_ref(), &cached, Path::new(from)).await
    } else {
        Prettier::locate_prettier_installation(fs.as_ref(), &cached, Path::new(from)).await
    }
}

/// A workspace root without prettier.
fn monorepo(workspaces: serde_json::Value) -> serde_json::Value {
    json!({
        "package.json": json!({ "workspaces": workspaces }).to_string(),
        "packages": {"web": {"package.json": "{}", "index.ts": ""}}
    })
}

#[gpui::test]
async fn prettier_is_only_found_where_a_project_installed_it(cx: &mut gpui::TestAppContext) {
    let installed = json!({"prettier": {"index.js": ""}});
    let cases = [
        (
            "no package.json next to node_modules",
            json!({"node_modules": installed, "index.ts": ""}),
            "/root/index.ts",
        ),
        (
            "package.json is a directory",
            json!({"node_modules": installed, "package.json": {"a": ""}, "index.ts": ""}),
            "/root/index.ts",
        ),
        (
            "prettier is a file",
            json!({"node_modules": {"prettier": ""}, "package.json": "{}", "index.ts": ""}),
            "/root/index.ts",
        ),
        (
            "not one of the workspaces",
            monorepo(json!(["apps/*"])),
            "/root/packages/web/index.ts",
        ),
    ];
    for (case, tree, from) in cases {
        let found = found_in(tree, from, false, cx).await;
        assert_eq!(found.ok(), Some(ControlFlow::Continue(None)), "{case}");
    }
}

#[gpui::test]
async fn the_prettier_ignore_file_is_the_one_of_an_enclosing_package(
    cx: &mut gpui::TestAppContext,
) {
    let cases = [
        (
            "none",
            json!({"package.json": "{}", "index.ts": ""}),
            "/root/index.ts",
            ControlFlow::Continue(None),
        ),
        (
            "no package.json beside it",
            json!({".prettierignore": "a", "project": {"index.ts": ""}}),
            "/root/project/index.ts",
            ControlFlow::Continue(None),
        ),
        (
            "a directory of that name",
            json!({".prettierignore": {"a": ""}, "package.json": "{}", "index.ts": ""}),
            "/root/index.ts",
            ControlFlow::Continue(None),
        ),
        (
            "in a parent package",
            json!({".prettierignore": "a", "package.json": "{}", "project": {"index.ts": ""}}),
            "/root/project/index.ts",
            ControlFlow::Continue(Some(PathBuf::from("/root"))),
        ),
        (
            "inside node_modules",
            json!({"node_modules": {"a": {"index.js": ""}}, "package.json": "{}"}),
            "/root/node_modules/a/index.js",
            ControlFlow::Break(()),
        ),
    ];
    for (case, tree, from, expected) in cases {
        let found = found_in(tree, from, true, cx).await;
        assert_eq!(found.ok(), Some(expected), "{case}");
    }
}

#[gpui::test]
async fn a_broken_package_json_or_a_missing_file_is_an_error(cx: &mut gpui::TestAppContext) {
    for ignore_file in [false, true] {
        let broken = json!({"package.json": "{not valid", "index.js": ""});
        let found = found_in(broken, "/root/index.js", ignore_file, cx).await;
        assert!(found.is_err(), "broken package.json, {ignore_file}");
        let found = found_in(json!({}), "/root/missing/a.js", ignore_file, cx).await;
        assert!(found.is_err(), "missing file, {ignore_file}");
    }
}

#[gpui::test]
async fn a_workspace_root_has_to_have_prettier_installed(cx: &mut gpui::TestAppContext) {
    let tree = monorepo(json!([42, "packages/web"]));
    let found = found_in(tree, "/root/packages/web/index.ts", false, cx).await;
    let error = found.map_err(|error| error.to_string());
    assert!(
        matches!(&error, Err(message) if message.contains("workspace root")),
        "{error:?}"
    );
}
