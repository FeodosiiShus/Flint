#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]
#![expect(
    clippy::unwrap_used,
    reason = "Older code, has to return errors instead"
)]
#[cfg(feature = "load-grammars")]
mod highlight_only;

use std::borrow::Cow;

use anyhow::Context as _;
use language_core::{LanguageConfig, LanguageQueries, QueryFile, QueryFileContents};

// Dev builds read the checkout's query files at runtime instead of embedding
// them; see the `assets` crate for the rationale.
util::fs_embed! {
    struct GrammarDir,
    crate_relative = "src/",
    root_relative = "crates/grammars/src",
    exclude = ["*.rs"],
}

/// Languages that only get syntax highlighting, without a language server or other tooling.
pub const HIGHLIGHT_ONLY_LANGUAGES: &[&str] = &[
    "awk",
    "batch",
    "caddy",
    "clojure",
    "cmake",
    "cpp",
    "csharp",
    "dart",
    "dockerfile",
    "elixir",
    "erlang",
    "fish",
    "gitattributes",
    "graphql",
    "groovy",
    "hcl",
    "html",
    "ini",
    "java",
    "jinja2",
    "jq",
    "just",
    "kdl",
    "kotlin",
    "less",
    "lua",
    "make",
    "meson",
    "nginx",
    "ninja",
    "nix",
    "objc",
    "perl",
    "php",
    "powershell",
    "prisma",
    "proto",
    "r",
    "rego",
    "ron",
    "ruby",
    "scala",
    "scss",
    "solidity",
    "sql",
    "ssh_config",
    "starlark",
    "svelte",
    "swift",
    "textproto",
    "thrift",
    "toml",
    "typst",
    "vim",
    "vue",
    "wit",
    "xml",
    "zig",
];

/// Register all built-in native tree-sitter grammars with the provided registration function.
///
/// Each grammar is registered as a `(&str, tree_sitter_language::LanguageFn)` pair.
/// This must be called before loading language configs/queries.
#[cfg(feature = "load-grammars")]
pub fn native_grammars() -> Vec<(Cow<'static, str>, tree_sitter::Language)> {
    [
        ("bash", tree_sitter_bash::LANGUAGE.into()),
        ("c", tree_sitter_c::LANGUAGE.into()),
        ("css", tree_sitter_css::LANGUAGE.into()),
        ("diff", tree_sitter_diff::LANGUAGE.into()),
        ("go", tree_sitter_go::LANGUAGE.into()),
        ("gomod", tree_sitter_go_mod::LANGUAGE.into()),
        ("gowork", tree_sitter_gowork::LANGUAGE.into()),
        ("jsdoc", tree_sitter_jsdoc::LANGUAGE.into()),
        ("json", tree_sitter_json::LANGUAGE.into()),
        ("jsonc", tree_sitter_json::LANGUAGE.into()),
        ("markdown", tree_sitter_md::LANGUAGE.into()),
        ("markdown-inline", tree_sitter_md::INLINE_LANGUAGE.into()),
        ("python", tree_sitter_python::LANGUAGE.into()),
        ("regex", tree_sitter_regex::LANGUAGE.into()),
        ("rust", tree_sitter_rust::LANGUAGE.into()),
        ("tsx", tree_sitter_typescript::LANGUAGE_TSX.into()),
        (
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        ),
        ("yaml", tree_sitter_yaml::LANGUAGE.into()),
        ("gitcommit", tree_sitter_gitcommit::LANGUAGE.into()),
    ]
    .into_iter()
    .map(|(name, language)| (Cow::Borrowed(name), language))
    .chain(highlight_only::native_grammars().map(|(name, language)| (Cow::Owned(name), language)))
    .collect()
}

/// Load and parse the `config.toml` for a given language name.
pub fn load_config(name: &str) -> LanguageConfig {
    let config_toml = String::from_utf8(
        GrammarDir::get(&format!("{}/config.toml", name))
            .unwrap_or_else(|| panic!("missing config for language {:?}", name))
            .data
            .to_vec(),
    )
    .unwrap();

    let config = LanguageConfig::from_toml(&config_toml)
        .with_context(|| format!("failed to load config.toml for language {name:?}"))
        .unwrap();

    config
}

/// Load and parse the `config.toml` for a given language name, stripping fields
/// that require grammar support when grammars are not loaded.
pub fn load_config_for_feature(name: &str, grammars_loaded: bool) -> LanguageConfig {
    let config = load_config(name);

    if grammars_loaded {
        config
    } else {
        LanguageConfig {
            name: config.name,
            matcher: config.matcher,
            jsx_tag_auto_close: config.jsx_tag_auto_close,
            ..Default::default()
        }
    }
}

/// Get a raw embedded file by path (relative to `src/`).
///
/// Returns the file data as bytes, or `None` if the file does not exist.
pub fn get_file(path: &str) -> Option<rust_embed::EmbeddedFile> {
    GrammarDir::get(path)
}

/// Load all Tree-sitter query files for a given language name.
pub fn load_queries(name: &str) -> LanguageQueries {
    #[cfg(feature = "load-grammars")]
    let default_queries = highlight_only::default_queries(name);
    #[cfg(not(feature = "load-grammars"))]
    let default_queries = Vec::new();

    let query_files = GrammarDir::iter().filter_map(|path| {
        let file_name = path.strip_prefix(name)?.strip_prefix('/')?;
        let query_file = file_name.parse::<QueryFile>().ok()?;
        let contents = match GrammarDir::get(path.as_ref())?.data {
            Cow::Borrowed(bytes) => Cow::Borrowed(std::str::from_utf8(bytes).ok()?),
            Cow::Owned(bytes) => Cow::Owned(String::from_utf8(bytes).ok()?),
        };
        Some(QueryFileContents::new(query_file, contents))
    });
    #[cfg_attr(not(feature = "load-grammars"), allow(unused_mut))]
    let mut queries = LanguageQueries::from_files(default_queries.into_iter().chain(query_files));

    #[cfg(feature = "load-grammars")]
    if HIGHLIGHT_ONLY_LANGUAGES.contains(&name) {
        queries.highlights = queries
            .highlights
            .map(|query| Cow::Owned(highlight_only::normalize_highlights(name, &query)));
    }
    queries
}
