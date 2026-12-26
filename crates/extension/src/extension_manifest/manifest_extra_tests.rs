#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1633 lines")
)]
use super::*;
use crate::{
    DownloadFileCapability, ExtensionCapability, NpmInstallPackageCapability, ProcessExecCapability,
};
use collections::BTreeMap;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use url::Url;
use util::rel_path::rel_path_buf;

fn parse_manifest(toml_text: &str) -> ExtensionManifest {
    toml::from_str(toml_text).expect("manifest should parse")
}

fn minimal_manifest() -> ExtensionManifest {
    parse_manifest(
        r#"
id = "test"
name = "Test"
version = "1.0.0"
schema_version = 1
"#,
    )
}

macro_rules! valid_id_cases {
    ($($name:ident: $id:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert!(check_extension_id($id).is_ok(), "expected valid id {:?}", $id);
            }
        )*
    };
}

macro_rules! invalid_id_cases {
    ($($name:ident: $id:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let error = check_extension_id($id).expect_err("expected invalid id");
                assert!(error.to_string().contains("invalid extension id"), "{}", error);
            }
        )*
    };
}

valid_id_cases!(
    valid_id_simple_letters: "html",
    valid_id_with_digits: "html5",
    valid_id_with_dash: "my-extension",
    valid_id_with_underscore: "my_extension",
    valid_id_mixed_characters: "my-extension_2",
    valid_id_single_letter: "a",
    valid_id_uppercase: "MyExtension",
    valid_id_numeric: "12345",
    valid_id_space_inside: "my extension",
    valid_id_colon_inside: "ruby:3",
    valid_id_at_sign_inside: "foo@bar",
    valid_id_unicode_letters: "расширение",
    valid_id_embedded_dot: "my.extension",
    valid_id_trailing_dot: "extension.",
    valid_id_plus_inside: "c++",
    valid_id_hash_inside: "c#",
);

invalid_id_cases!(
    invalid_id_empty: "",
    invalid_id_single_dot: ".",
    invalid_id_double_dot: "..",
    invalid_id_leading_dot_name: ".compiled-components",
    invalid_id_leading_dot_short: ".hidden",
    invalid_id_forward_slash: "a/b",
    invalid_id_trailing_forward_slash: "a/",
    invalid_id_leading_forward_slash: "/a",
    invalid_id_backslash: "a\\b",
    invalid_id_leading_backslash: "\\a",
    invalid_id_parent_escape: "../escape",
    invalid_id_current_escape: "./here",
    invalid_id_nested_path: "a/b/c",
    invalid_id_windows_drive: "C:\\ext",
    invalid_id_nul_byte: "a\0b",
    invalid_id_only_nul: "\0",
    invalid_id_dot_slash_dot: "./.",
);

#[test]
fn parse_minimal_manifest_defaults() {
    let manifest = minimal_manifest();
    assert_eq!(manifest.id.as_ref(), "test");
    assert_eq!(manifest.name, "Test");
    assert_eq!(manifest.version.as_ref(), "1.0.0");
    assert_eq!(manifest.schema_version, SchemaVersion::CURRENT);
    assert_eq!(manifest.description, None);
    assert_eq!(manifest.repository, None);
    assert!(manifest.authors.is_empty());
    assert_eq!(manifest.lib, LibManifestEntry::default());
    assert!(manifest.themes.is_empty());
    assert!(manifest.icon_themes.is_empty());
    assert!(manifest.languages.is_empty());
    assert!(manifest.grammars.is_empty());
    assert!(manifest.language_servers.is_empty());
    assert_eq!(manifest.snippets, None);
    assert!(manifest.capabilities.is_empty());
    assert!(manifest.debug_adapters.is_empty());
    assert!(manifest.debug_locators.is_empty());
}

#[test]
fn parse_manifest_metadata_fields() {
    let manifest = parse_manifest(
        r#"
id = "meta"
name = "Meta"
version = "2.3.4"
schema_version = 1
description = "A test extension"
repository = "https://example.com/repo"
authors = ["Alice", "Bob"]
"#,
    );
    assert_eq!(manifest.id.as_ref(), "meta");
    assert_eq!(manifest.description.as_deref(), Some("A test extension"));
    assert_eq!(
        manifest.repository.as_deref(),
        Some("https://example.com/repo")
    );
    assert_eq!(manifest.authors, vec!["Alice", "Bob"]);
}

#[test]
fn parse_manifest_schema_version_zero() {
    let manifest = parse_manifest(
        r#"
id = "legacy"
name = "Legacy"
version = "0.1.0"
schema_version = 0
"#,
    );
    assert_eq!(manifest.schema_version, SchemaVersion::ZERO);
    assert!(manifest.schema_version.is_v0());
}

#[test]
fn parse_manifest_nonzero_schema_version() {
    let manifest = parse_manifest(
        r#"
id = "future"
name = "Future"
version = "0.1.0"
schema_version = 7
"#,
    );
    assert_eq!(manifest.schema_version, SchemaVersion(7));
    assert!(!manifest.schema_version.is_v0());
}

#[test]
fn parse_manifest_lib_rust_kind_and_version() {
    let manifest = parse_manifest(
        r#"
id = "lib-ext"
name = "Lib"
version = "1.0.0"
schema_version = 1

[lib]
kind = "Rust"
version = "1.2.3"
"#,
    );
    assert_eq!(manifest.lib.kind, Some(ExtensionLibraryKind::Rust));
    assert_eq!(manifest.lib.version, Some(Version::new(1, 2, 3)));
}

#[test]
fn parse_manifest_lib_partial_entries() {
    let kind_only = parse_manifest(
        r#"
id = "kind-only"
name = "Kind"
version = "1.0.0"
schema_version = 1

[lib]
kind = "Rust"
"#,
    );
    assert_eq!(kind_only.lib.kind, Some(ExtensionLibraryKind::Rust));
    assert_eq!(kind_only.lib.version, None);
    let version_only = parse_manifest(
        r#"
id = "version-only"
name = "Version"
version = "1.0.0"
schema_version = 1

[lib]
version = "0.0.1"
"#,
    );
    assert_eq!(version_only.lib.kind, None);
    assert_eq!(version_only.lib.version, Some(Version::new(0, 0, 1)));
}

#[test]
fn parse_manifest_invalid_lib_kind_errors() {
    let result = toml::from_str::<ExtensionManifest>(
        r#"
id = "bad"
name = "Bad"
version = "1.0.0"
schema_version = 1

[lib]
kind = "Python"
"#,
    );
    assert!(result.is_err());
}

#[test]
fn parse_manifest_invalid_lib_version_errors() {
    let result = toml::from_str::<ExtensionManifest>(
        r#"
id = "bad"
name = "Bad"
version = "1.0.0"
schema_version = 1

[lib]
version = "not-semver"
"#,
    );
    assert!(result.is_err());
}

#[test]
fn parse_manifest_themes_and_icon_themes() {
    let manifest = parse_manifest(
        r#"
id = "themes"
name = "Themes"
version = "1.0.0"
schema_version = 1
themes = ["themes/dark.json", "themes/light.json"]
icon_themes = ["icons/main.json"]
"#,
    );
    assert_eq!(
        manifest.themes,
        vec![
            rel_path_buf("themes/dark.json"),
            rel_path_buf("themes/light.json")
        ]
    );
    assert_eq!(manifest.icon_themes, vec![rel_path_buf("icons/main.json")]);
}

#[test]
fn parse_manifest_languages() {
    let manifest = parse_manifest(
        r#"
id = "langs"
name = "Langs"
version = "1.0.0"
schema_version = 1
languages = ["languages/rust", "languages/toml"]
"#,
    );
    assert_eq!(
        manifest.languages,
        vec![
            rel_path_buf("languages/rust"),
            rel_path_buf("languages/toml")
        ]
    );
}

#[test]
fn parse_manifest_grammars_with_rev_and_path() {
    let manifest = parse_manifest(
        r#"
id = "grammars"
name = "Grammars"
version = "1.0.0"
schema_version = 1

[grammars.rust]
repository = "https://github.com/tree-sitter/tree-sitter-rust"
rev = "abc123"
path = "tree-sitter-rust"

[grammars.toml]
repository = "https://github.com/tree-sitter/tree-sitter-toml"
rev = "def456"
"#,
    );
    let rust = &manifest.grammars["rust"];
    assert_eq!(
        rust.repository,
        "https://github.com/tree-sitter/tree-sitter-rust"
    );
    assert_eq!(rust.rev, "abc123");
    assert_eq!(rust.path.as_deref(), Some("tree-sitter-rust"));
    let toml_grammar = &manifest.grammars["toml"];
    assert_eq!(toml_grammar.rev, "def456");
    assert_eq!(toml_grammar.path, None);
}

#[test]
fn parse_manifest_grammar_commit_alias() {
    let manifest = parse_manifest(
        r#"
id = "grammars"
name = "Grammars"
version = "1.0.0"
schema_version = 1

[grammars.json]
repository = "https://example.com/json"
commit = "deadbeef"
"#,
    );
    assert_eq!(manifest.grammars["json"].rev, "deadbeef");
}

#[test]
fn parse_manifest_grammar_missing_repository_errors() {
    let result = toml::from_str::<ExtensionManifest>(
        r#"
id = "grammars"
name = "Grammars"
version = "1.0.0"
schema_version = 1

[grammars.json]
rev = "deadbeef"
"#,
    );
    assert!(result.is_err());
}

#[test]
fn parse_manifest_language_server_deprecated_language_field() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.rust-analyzer]
language = "Rust"
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("rust-analyzer")];
    let languages: Vec<_> = server.languages().into_iter().collect();
    assert_eq!(languages, vec![LanguageName::new("Rust")]);
}

#[test]
fn parse_manifest_language_server_languages_list() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.multi]
languages = ["Rust", "TOML"]
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("multi")];
    let languages: Vec<_> = server.languages().into_iter().collect();
    assert_eq!(
        languages,
        vec![LanguageName::new("Rust"), LanguageName::new("TOML")]
    );
}

#[test]
fn parse_manifest_language_server_languages_list_overrides_deprecated_language() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.mixed]
language = "Old"
languages = ["New"]
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("mixed")];
    let languages: Vec<_> = server.languages().into_iter().collect();
    assert_eq!(languages, vec![LanguageName::new("New")]);
}

#[test]
fn parse_manifest_language_server_language_ids() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.ids]
languages = ["Rust"]

[language_servers.ids.language_ids]
Rust = "rust"
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("ids")];
    assert_eq!(
        server
            .language_ids
            .get(&LanguageName::new("Rust"))
            .map(String::as_str),
        Some("rust")
    );
}

#[test]
fn parse_manifest_language_server_code_action_kinds() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.actions]
languages = ["Rust"]
code_action_kinds = ["quickfix", "refactor"]
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("actions")];
    assert_eq!(
        server.code_action_kinds,
        Some(vec![
            lsp::CodeActionKind::QUICKFIX,
            lsp::CodeActionKind::REFACTOR,
        ])
    );
}

#[test]
fn parse_manifest_language_server_opt_in_languages() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.opt]
languages = ["Rust", "Markdown"]
opt_in_languages = ["Rust"]
"#,
    );
    let server = &manifest.language_servers[&LanguageServerName::new_static("opt")];
    assert!(server.is_opt_in_for(&LanguageName::new("Rust")));
    assert!(!server.is_opt_in_for(&LanguageName::new("Markdown")));
    assert_eq!(server.opt_in_languages().len(), 1);
}

#[test]
fn parse_manifest_snippets_single_string() {
    let manifest = parse_manifest(
        r#"
id = "snippets"
name = "Snippets"
version = "1.0.0"
schema_version = 1
snippets = "snippets/main.json"
"#,
    );
    assert_eq!(
        manifest.snippets,
        Some(ExtensionSnippets::Single(PathBuf::from(
            "snippets/main.json"
        )))
    );
}

#[test]
fn parse_manifest_snippets_multiple_paths() {
    let manifest = parse_manifest(
        r#"
id = "snippets"
name = "Snippets"
version = "1.0.0"
schema_version = 1
snippets = ["a.json", "b.json"]
"#,
    );
    assert_eq!(
        manifest.snippets,
        Some(ExtensionSnippets::Multiple(vec![
            PathBuf::from("a.json"),
            PathBuf::from("b.json")
        ]))
    );
}

#[test]
fn parse_manifest_capabilities_all_kinds() {
    let manifest = parse_manifest(
        r#"
id = "caps"
name = "Caps"
version = "1.0.0"
schema_version = 1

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
"#,
    );
    assert_eq!(
        manifest.capabilities,
        vec![
            ExtensionCapability::ProcessExec(ProcessExecCapability {
                command: "git".to_string(),
                args: vec!["*".to_string()],
            }),
            ExtensionCapability::DownloadFile(DownloadFileCapability {
                host: "example.com".to_string(),
                path: vec!["files".to_string(), "*".to_string()],
            }),
            ExtensionCapability::NpmInstallPackage(NpmInstallPackageCapability {
                package: "react".to_string(),
            }),
        ]
    );
}

#[test]
fn parse_manifest_unknown_capability_kind_errors() {
    let result = toml::from_str::<ExtensionManifest>(
        r#"
id = "caps"
name = "Caps"
version = "1.0.0"
schema_version = 1

[[capabilities]]
kind = "unknown"
"#,
    );
    assert!(result.is_err());
}

#[test]
fn parse_manifest_debug_adapters_and_locators() {
    let manifest = parse_manifest(
        r#"
id = "debug"
name = "Debug"
version = "1.0.0"
schema_version = 1

[debug_adapters.adapter]
schema_path = "schemas/adapter.json"

[debug_adapters.default]
[debug_locators.llvm]
"#,
    );
    assert_eq!(
        manifest.debug_adapters["adapter"].schema_path,
        Some(rel_path_buf("schemas/adapter.json"))
    );
    assert_eq!(manifest.debug_adapters["default"].schema_path, None);
    assert!(manifest.debug_locators.contains_key("llvm"));
}

#[test]
fn parse_manifest_unknown_root_field_is_accepted() {
    let manifest = parse_manifest(
        r#"
id = "future"
name = "Future"
version = "1.0.0"
schema_version = 1
some_future_field = true
"#,
    );
    assert_eq!(manifest.id.as_ref(), "future");
}

#[test]
fn parse_manifest_missing_id_errors() {
    assert!(
        toml::from_str::<ExtensionManifest>(
            r#"
name = "No Id"
version = "1.0.0"
schema_version = 1
"#
        )
        .is_err()
    );
}

#[test]
fn parse_manifest_missing_name_errors() {
    assert!(
        toml::from_str::<ExtensionManifest>(
            r#"
id = "no-name"
version = "1.0.0"
schema_version = 1
"#
        )
        .is_err()
    );
}

#[test]
fn parse_manifest_missing_version_errors() {
    assert!(
        toml::from_str::<ExtensionManifest>(
            r#"
id = "no-version"
name = "No Version"
schema_version = 1
"#
        )
        .is_err()
    );
}

#[test]
fn parse_manifest_missing_schema_version_errors() {
    assert!(
        toml::from_str::<ExtensionManifest>(
            r#"
id = "no-schema"
name = "No Schema"
version = "1.0.0"
"#
        )
        .is_err()
    );
}

#[test]
fn parse_manifest_wrong_schema_version_type_errors() {
    assert!(
        toml::from_str::<ExtensionManifest>(
            r#"
id = "bad-schema"
name = "Bad Schema"
version = "1.0.0"
schema_version = "one"
"#
        )
        .is_err()
    );
}

#[test]
fn schema_version_display_and_ordering() {
    assert_eq!(SchemaVersion::ZERO.to_string(), "0");
    assert_eq!(SchemaVersion::CURRENT.to_string(), "1");
    assert_eq!(SchemaVersion(42).to_string(), "42");
    assert!(SchemaVersion(0) < SchemaVersion(1));
    assert!(SchemaVersion(1) < SchemaVersion(2));
    assert!(SchemaVersion(2) > SchemaVersion::CURRENT);
}

#[test]
fn schema_version_current_is_one() {
    assert_eq!(SchemaVersion::CURRENT, SchemaVersion(1));
    assert!(!SchemaVersion::CURRENT.is_v0());
}

#[test]
fn snippets_from_str_creates_single() {
    let snippets: ExtensionSnippets = "dir/snippets.json".into();
    assert_eq!(
        snippets,
        ExtensionSnippets::Single(PathBuf::from("dir/snippets.json"))
    );
}

#[test]
fn snippets_single_paths_iterator() {
    let snippets = ExtensionSnippets::Single(PathBuf::from("one.json"));
    let paths: Vec<_> = snippets.paths().collect();
    assert_eq!(paths, vec![&PathBuf::from("one.json")]);
}

#[test]
fn snippets_multiple_paths_iterator_preserves_order() {
    let snippets = ExtensionSnippets::Multiple(vec![
        PathBuf::from("a.json"),
        PathBuf::from("b.json"),
        PathBuf::from("c.json"),
    ]);
    let paths: Vec<_> = snippets.paths().cloned().collect();
    assert_eq!(
        paths,
        vec![
            PathBuf::from("a.json"),
            PathBuf::from("b.json"),
            PathBuf::from("c.json")
        ]
    );
}

#[test]
fn snippets_empty_multiple_paths_iterator() {
    let snippets = ExtensionSnippets::Multiple(vec![]);
    assert_eq!(snippets.paths().count(), 0);
}

#[test]
fn provides_nothing_for_minimal_manifest() {
    assert!(minimal_manifest().provides().is_empty());
}

#[test]
fn provides_themes_only() {
    let mut manifest = minimal_manifest();
    manifest.themes = vec![rel_path_buf("themes/a.json")];
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::Themes));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_icon_themes_only() {
    let mut manifest = minimal_manifest();
    manifest.icon_themes = vec![rel_path_buf("icons/a.json")];
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::IconThemes));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_languages_only() {
    let mut manifest = minimal_manifest();
    manifest.languages = vec![rel_path_buf("languages/rust")];
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::Languages));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_grammars_only() {
    let mut manifest = minimal_manifest();
    manifest
        .grammars
        .insert("rust".into(), GrammarManifestEntry::default());
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::Grammars));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_language_servers_only() {
    let mut manifest = minimal_manifest();
    manifest.language_servers.insert(
        LanguageServerName::new_static("ls"),
        LanguageServerManifestEntry::default(),
    );
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::LanguageServers));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_snippets_only() {
    let mut manifest = minimal_manifest();
    manifest.snippets = Some(ExtensionSnippets::Single(PathBuf::from("snippets.json")));
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::Snippets));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_debug_adapters_only() {
    let mut manifest = minimal_manifest();
    manifest
        .debug_adapters
        .insert("adapter".into(), DebugAdapterManifestEntry::default());
    let provides = manifest.provides();
    assert!(provides.contains(&cloud_api_types::ExtensionProvides::DebugAdapters));
    assert_eq!(provides.len(), 1);
}

#[test]
fn provides_debug_locators_are_not_a_provides_feature() {
    let mut manifest = minimal_manifest();
    manifest
        .debug_locators
        .insert("llvm".into(), DebugLocatorManifestEntry {});
    assert!(manifest.provides().is_empty());
}

#[test]
fn provides_ignores_capabilities() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::NpmInstallPackage(
        NpmInstallPackageCapability {
            package: "*".to_string(),
        },
    )];
    assert!(manifest.provides().is_empty());
}

#[test]
fn provides_all_supported_categories() {
    let mut manifest = minimal_manifest();
    manifest.themes = vec![rel_path_buf("themes/a.json")];
    manifest.icon_themes = vec![rel_path_buf("icons/a.json")];
    manifest.languages = vec![rel_path_buf("languages/rust")];
    manifest
        .grammars
        .insert("rust".into(), GrammarManifestEntry::default());
    manifest.language_servers.insert(
        LanguageServerName::new_static("ls"),
        LanguageServerManifestEntry::default(),
    );
    manifest.snippets = Some(ExtensionSnippets::Single(PathBuf::from("snippets.json")));
    manifest
        .debug_adapters
        .insert("adapter".into(), DebugAdapterManifestEntry::default());
    assert_eq!(manifest.provides().len(), 7);
}

#[test]
fn minimal_manifest_does_not_allow_remote_load() {
    let manifest = minimal_manifest();
    assert!(!manifest.allow_remote_load());
    assert!(manifest.remote_load().is_none());
}

#[test]
fn language_server_allows_remote_load() {
    let mut manifest = minimal_manifest();
    manifest.language_servers.insert(
        LanguageServerName::new_static("ls"),
        LanguageServerManifestEntry::default(),
    );
    assert!(manifest.allow_remote_load());
    assert!(manifest.remote_load().is_some());
}

#[test]
fn debug_adapter_allows_remote_load() {
    let mut manifest = minimal_manifest();
    manifest
        .debug_adapters
        .insert("adapter".into(), DebugAdapterManifestEntry::default());
    assert!(manifest.allow_remote_load());
    assert!(manifest.remote_load().is_some());
}

#[test]
fn debug_locator_allows_remote_load() {
    let mut manifest = minimal_manifest();
    manifest
        .debug_locators
        .insert("llvm".into(), DebugLocatorManifestEntry {});
    assert!(manifest.allow_remote_load());
    assert!(manifest.remote_load().is_some());
}

#[test]
fn themes_alone_do_not_allow_remote_load() {
    let mut manifest = minimal_manifest();
    manifest.themes = vec![rel_path_buf("themes/a.json")];
    assert!(!manifest.allow_remote_load());
}

#[test]
fn remote_load_language_dependencies_collects_all_languages() {
    let manifest = parse_manifest(
        r#"
id = "servers"
name = "Servers"
version = "1.0.0"
schema_version = 1

[language_servers.one]
languages = ["Rust", "TOML"]

[language_servers.two]
language = "JSON"
"#,
    );
    let remote = manifest.remote_load().expect("remote load enabled");
    let mut dependencies: Vec<_> = remote.language_dependencies().collect();
    dependencies.sort_by(|a, b| a.as_ref().cmp(b.as_ref()));
    assert_eq!(
        dependencies,
        vec![
            LanguageName::new("JSON"),
            LanguageName::new("Rust"),
            LanguageName::new("TOML")
        ]
    );
}

#[test]
fn remote_load_language_dependencies_empty_without_servers() {
    let mut manifest = minimal_manifest();
    manifest
        .debug_adapters
        .insert("adapter".into(), DebugAdapterManifestEntry::default());
    let remote = manifest.remote_load().expect("remote load enabled");
    assert_eq!(remote.language_dependencies().count(), 0);
}

#[test]
fn language_server_entry_languages_defaults_empty() {
    let entry = LanguageServerManifestEntry::default();
    assert_eq!(entry.languages().into_iter().count(), 0);
    assert!(entry.opt_in_languages().is_empty());
    assert!(!entry.is_opt_in_for(&LanguageName::new("Rust")));
}

#[test]
fn language_server_entry_languages_list_chain_without_language() {
    let entry = LanguageServerManifestEntry {
        languages: vec![LanguageName::new("Rust"), LanguageName::new("TOML")],
        ..Default::default()
    };
    let languages: Vec<_> = entry.languages().into_iter().collect();
    assert_eq!(
        languages,
        vec![LanguageName::new("Rust"), LanguageName::new("TOML")]
    );
}

#[test]
fn language_server_entry_deprecated_language_used_when_list_empty() {
    let entry = LanguageServerManifestEntry {
        language: Some(LanguageName::new("Python")),
        ..Default::default()
    };
    let languages: Vec<_> = entry.languages().into_iter().collect();
    assert_eq!(languages, vec![LanguageName::new("Python")]);
}

#[test]
fn language_server_entry_languages_list_beats_deprecated_language() {
    let entry = LanguageServerManifestEntry {
        language: Some(LanguageName::new("Python")),
        languages: vec![LanguageName::new("Rust")],
        ..Default::default()
    };
    let languages: Vec<_> = entry.languages().into_iter().collect();
    assert_eq!(languages, vec![LanguageName::new("Rust")]);
}

#[test]
fn build_adapter_schema_path_uses_explicit_path() {
    let entry = DebugAdapterManifestEntry {
        schema_path: Some(rel_path_buf("custom/schema.json")),
    };
    assert_eq!(
        build_debug_adapter_schema_path(&Arc::from("adapter"), &entry).unwrap(),
        rel_path_buf("custom/schema.json")
    );
}

#[test]
fn build_adapter_schema_path_builds_default_for_name() {
    let entry = DebugAdapterManifestEntry::default();
    assert_eq!(
        build_debug_adapter_schema_path(&Arc::from("lldb"), &entry).unwrap(),
        rel_path_buf("debug_adapter_schemas/lldb.json")
    );
}

#[test]
fn build_adapter_schema_path_sanitizes_extension_from_name() {
    let entry = DebugAdapterManifestEntry::default();
    assert_eq!(
        build_debug_adapter_schema_path(&Arc::from("my.adapter"), &entry).unwrap(),
        rel_path_buf("debug_adapter_schemas/my.json")
    );
}

#[test]
fn build_adapter_schema_path_handles_nested_name_extension() {
    let entry = DebugAdapterManifestEntry::default();
    assert_eq!(
        build_debug_adapter_schema_path(&Arc::from("go_delve"), &entry).unwrap(),
        rel_path_buf("debug_adapter_schemas/go_delve.json")
    );
}

macro_rules! process_allows_cases {
    ($($name:ident: $command:expr, $pattern:expr, $desired_command:expr, $desired_args:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let capability = ProcessExecCapability {
                    command: $command.to_string(),
                    args: $pattern.iter().map(|arg: &&str| arg.to_string()).collect(),
                };
                assert_eq!(capability.allows($desired_command, $desired_args), $expected);
            }
        )*
    };
}

process_allows_cases!(
    process_allows_exact_command_no_args: "ls", &[], "ls", &[] as &[&str] => true,
    process_allows_exact_command_wrong_command: "ls", &[], "pwd", &[] as &[&str] => false,
    process_allows_wildcard_command: "*", &[], "anything", &[] as &[&str] => true,
    process_allows_wildcard_command_with_args: "*", &["a"], "anything", &["a"] => true,
    process_allows_exact_single_arg: "ls", &["-la"], "ls", &["-la"] => true,
    process_allows_exact_single_arg_mismatch: "ls", &["-la"], "ls", &["-l"] => false,
    process_allows_missing_desired_arg: "ls", &["-la"], "ls", &[] as &[&str] => false,
    process_allows_extra_desired_arg: "ls", &["-la"], "ls", &["-la", "-h"] => false,
    process_allows_single_wildcard_matches: "git", &["*"], "git", &["status"] => true,
    process_allows_single_wildcard_matches_other: "git", &["*"], "git", &["commit"] => true,
    process_allows_single_wildcard_rejects_extra_arg: "git", &["*"], "git", &["status", "-s"] => false,
    process_allows_single_wildcard_rejects_no_arg: "git", &["*"], "git", &[] as &[&str] => false,
    process_allows_double_wildcard_zero_trailing: "cargo", &["test", "**"], "cargo", &["test"] => true,
    process_allows_double_wildcard_one_trailing: "cargo", &["test", "**"], "cargo", &["test", "--all"] => true,
    process_allows_double_wildcard_many_trailing: "cargo", &["test", "**"], "cargo", &["test", "--all", "--no-fail-fast"] => true,
    process_allows_double_wildcard_wrong_prefix: "cargo", &["test", "**"], "cargo", &["build"] => false,
    process_allows_double_wildcard_first_position: "tool", &["**"], "tool", &["a", "b", "c"] => true,
    process_allows_double_wildcard_first_position_no_args: "tool", &["**"], "tool", &[] as &[&str] => true,
    process_allows_mixed_wildcards_exact_then_star: "docker", &["run", "*"], "docker", &["run", "nginx"] => true,
    process_allows_mixed_wildcards_missing_star_arg: "docker", &["run", "*"], "docker", &["run"] => false,
    process_allows_mixed_wildcards_extra_after_star: "docker", &["run", "*"], "docker", &["run", "nginx", "bash"] => false,
    process_allows_mixed_wildcards_star_then_double_star: "docker", &["run", "*", "**"], "docker", &["run", "ubuntu", "bash"] => true,
    process_allows_mixed_wildcards_star_then_double_star_long: "docker", &["run", "*", "**"], "docker", &["run", "alpine", "sh", "-c", "echo"] => true,
    process_allows_mixed_wildcards_star_then_double_star_missing_star: "docker", &["run", "*", "**"], "docker", &["run"] => false,
    process_allows_mixed_wildcards_wrong_literal: "docker", &["run", "*", "**"], "docker", &["ps"] => false,
    process_allows_exact_multiple_args: "git", &["commit", "-m", "msg"], "git", &["commit", "-m", "msg"] => true,
    process_allows_exact_multiple_args_mismatch_last: "git", &["commit", "-m", "msg"], "git", &["commit", "-m", "other"] => false,
    process_allows_exact_multiple_args_mismatch_middle: "git", &["commit", "-m", "msg"], "git", &["commit", "--amend", "msg"] => false,
    process_allows_empty_pattern_rejects_arg: "true", &[], "true", &["--help"] => false,
    process_allows_star_matches_empty_string: "echo", &["*"], "echo", &[""] => true,
    process_allows_literal_matches_empty_string: "echo", &[""], "echo", &[""] => true,
    process_allows_case_sensitive_command: "LS", &[], "ls", &[] as &[&str] => false,
    process_allows_case_sensitive_arg: "grep", &["Foo"], "grep", &["foo"] => false,
    process_allows_double_star_not_trailing_still_short_circuits: "tool", &["**", "never"], "tool", &["x"] => true,
);

macro_rules! download_allows_cases {
    ($($name:ident: $host:expr, $pattern:expr, $url:expr => $expected:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let capability = DownloadFileCapability {
                    host: $host.to_string(),
                    path: $pattern.iter().map(|segment: &&str| segment.to_string()).collect(),
                };
                let url = Url::parse($url).expect("valid url");
                assert_eq!(capability.allows(&url), $expected);
            }
        )*
    };
}

download_allows_cases!(
    download_allows_exact_host_and_empty_segment: "example.com", &[""], "https://example.com/" => true,
    download_allows_exact_host_and_file: "example.com", &["file.txt"], "https://example.com/file.txt" => true,
    download_allows_exact_host_mismatch: "example.com", &["file.txt"], "https://other.com/file.txt" => false,
    download_allows_wildcard_host: "*", &["file.txt"], "https://any.example/file.txt" => true,
    download_allows_host_subdomain_not_matched: "example.com", &["file.txt"], "https://sub.example.com/file.txt" => false,
    download_allows_wildcard_path_segment: "example.com", &["*"], "https://example.com/file.txt" => true,
    download_allows_wildcard_path_nested: "example.com", &["dir", "*"], "https://example.com/dir/file.txt" => true,
    download_allows_wildcard_path_wrong_literal: "example.com", &["dir", "*"], "https://example.com/other/file.txt" => false,
    download_allows_wildcard_path_missing_segment: "example.com", &["dir", "*"], "https://example.com/dir" => false,
    download_allows_double_wildcard_zero_trailing: "example.com", &["files", "**"], "https://example.com/files" => true,
    download_allows_double_wildcard_one_trailing: "example.com", &["files", "**"], "https://example.com/files/a" => true,
    download_allows_double_wildcard_many_trailing: "example.com", &["files", "**"], "https://example.com/files/a/b/c" => true,
    download_allows_double_wildcard_wrong_prefix: "example.com", &["files", "**"], "https://example.com/other/a" => false,
    download_allows_double_wildcard_first_single_trailing: "example.com", &["**"], "https://example.com/a" => true,
    download_allows_double_wildcard_first_many_trailing: "example.com", &["**"], "https://example.com/a/b/c" => true,
    download_allows_double_wildcard_first_root: "example.com", &["**"], "https://example.com/" => true,
    download_allows_path_longer_than_pattern: "example.com", &["a"], "https://example.com/a/b" => false,
    download_allows_path_shorter_than_pattern: "example.com", &["a", "b"], "https://example.com/a" => false,
    download_allows_exact_multiple_segments: "example.com", &["a", "b", "c"], "https://example.com/a/b/c" => true,
    download_allows_exact_multiple_segment_mismatch: "example.com", &["a", "b"], "https://example.com/a/c" => false,
    download_allows_query_string_ignored: "example.com", &["file"], "https://example.com/file?x=1" => true,
    download_allows_fragment_ignored: "example.com", &["file"], "https://example.com/file#frag" => true,
    download_allows_port_ignored_in_host_match: "example.com", &["file"], "https://example.com:8443/file" => true,
    download_allows_http_scheme_allowed: "example.com", &["file"], "http://example.com/file" => true,
    download_allows_empty_pattern_rejects_root_segment: "*", &[], "https://a.b/" => false,
    download_allows_empty_host_literal_rejects: "example.com", &[], "https://other.example/" => false,
    download_allows_star_matches_trailing_slash_segment: "example.com", &["*"], "https://example.com/a/" => false,
    download_allows_double_star_not_last_segment_short_circuits: "example.com", &["**", "never"], "https://example.com/a" => true,
    download_allows_case_sensitive_host: "Example.com", &[], "https://example.com/" => false,
    download_allows_case_sensitive_path: "example.com", &["File"], "https://example.com/file" => false,
);

#[test]
fn download_rejects_file_url_without_host() {
    let capability = DownloadFileCapability {
        host: "*".to_string(),
        path: vec!["*".to_string()],
    };
    let url = Url::parse("file:///tmp/file").unwrap();
    assert!(!capability.allows(&url));
}

#[test]
fn download_rejects_mailto_url_without_host() {
    let capability = DownloadFileCapability {
        host: "*".to_string(),
        path: vec![],
    };
    let url = Url::parse("mailto:user@example.com").unwrap();
    assert!(!capability.allows(&url));
}

#[test]
fn download_rejects_data_url_without_host() {
    let capability = DownloadFileCapability {
        host: "*".to_string(),
        path: vec![],
    };
    let url = Url::parse("data:text/plain,hello").unwrap();
    assert!(!capability.allows(&url));
}

#[test]
fn npm_capability_wildcard_allows_any_package() {
    let capability = NpmInstallPackageCapability {
        package: "*".to_string(),
    };
    assert!(capability.allows("react"));
    assert!(capability.allows("@scope/pkg"));
    assert!(capability.allows(""));
}

#[test]
fn npm_capability_exact_package_allowed() {
    let capability = NpmInstallPackageCapability {
        package: "react".to_string(),
    };
    assert!(capability.allows("react"));
}

#[test]
fn npm_capability_rejects_other_package() {
    let capability = NpmInstallPackageCapability {
        package: "react".to_string(),
    };
    assert!(!capability.allows("react-dom"));
    assert!(!capability.allows("malicious"));
    assert!(!capability.allows(""));
}

#[test]
fn npm_capability_is_case_sensitive() {
    let capability = NpmInstallPackageCapability {
        package: "react".to_string(),
    };
    assert!(!capability.allows("React"));
}

#[test]
fn npm_capability_scoped_package_exact_match() {
    let capability = NpmInstallPackageCapability {
        package: "@scope/pkg".to_string(),
    };
    assert!(capability.allows("@scope/pkg"));
    assert!(!capability.allows("@scope/other"));
}

#[test]
fn manifest_allow_exec_accepts_listed_capability() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
        command: "git".to_string(),
        args: vec!["*".to_string()],
    })];
    assert!(manifest.allow_exec("git", &["status"]).is_ok());
}

#[test]
fn manifest_allow_exec_rejects_unlisted_command() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
        command: "git".to_string(),
        args: vec!["*".to_string()],
    })];
    let error = manifest.allow_exec("npm", &["install"]).unwrap_err();
    assert!(error.to_string().contains("process:exec"));
}

#[test]
fn manifest_allow_exec_rejects_unlisted_args() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
        command: "git".to_string(),
        args: vec!["status".to_string()],
    })];
    assert!(manifest.allow_exec("git", &["status"]).is_ok());
    assert!(manifest.allow_exec("git", &["commit"]).is_err());
}

#[test]
fn manifest_allow_exec_ignores_non_process_capabilities() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::NpmInstallPackage(
        NpmInstallPackageCapability {
            package: "*".to_string(),
        },
    )];
    assert!(manifest.allow_exec("git", &[] as &[&str]).is_err());
}

#[test]
fn manifest_allow_exec_no_capabilities_rejects() {
    let manifest = minimal_manifest();
    assert!(manifest.allow_exec("echo", &["hi"]).is_err());
}

#[test]
fn manifest_allow_exec_accepts_any_of_multiple_process_capabilities() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![
        ExtensionCapability::ProcessExec(ProcessExecCapability {
            command: "git".to_string(),
            args: vec!["status".to_string()],
        }),
        ExtensionCapability::ProcessExec(ProcessExecCapability {
            command: "npm".to_string(),
            args: vec!["install".to_string()],
        }),
    ];
    assert!(manifest.allow_exec("git", &["status"]).is_ok());
    assert!(manifest.allow_exec("npm", &["install"]).is_ok());
    assert!(manifest.allow_exec("cargo", &["test"]).is_err());
}

#[test]
fn manifest_allow_exec_wildcard_command_accepts_any() {
    let mut manifest = minimal_manifest();
    manifest.capabilities = vec![ExtensionCapability::ProcessExec(ProcessExecCapability {
        command: "*".to_string(),
        args: vec!["**".to_string()],
    })];
    assert!(manifest.allow_exec("python", &["-c", "print(1)"]).is_ok());
    assert!(manifest.allow_exec("bash", &[] as &[&str]).is_ok());
}

#[test]
fn old_manifest_conversion_sets_id_and_schema_zero() {
    let old = OldExtensionManifest {
        name: "Old".to_string(),
        version: Arc::from("1.0.0"),
        description: Some("Desc".to_string()),
        repository: Some("https://example.com".to_string()),
        authors: vec!["Alice".to_string()],
        themes: BTreeMap::default(),
        languages: BTreeMap::default(),
        grammars: BTreeMap::default(),
    };
    let manifest = manifest_from_old_manifest(old, "old-id");
    assert_eq!(manifest.id.as_ref(), "old-id");
    assert_eq!(manifest.name, "Old");
    assert_eq!(manifest.version.as_ref(), "1.0.0");
    assert_eq!(manifest.description.as_deref(), Some("Desc"));
    assert_eq!(manifest.repository.as_deref(), Some("https://example.com"));
    assert_eq!(manifest.authors, vec!["Alice"]);
    assert_eq!(manifest.schema_version, SchemaVersion::ZERO);
    assert_eq!(manifest.lib, LibManifestEntry::default());
    assert!(manifest.icon_themes.is_empty());
    assert!(manifest.language_servers.is_empty());
    assert_eq!(manifest.snippets, None);
    assert!(manifest.capabilities.is_empty());
    assert!(manifest.debug_adapters.is_empty());
    assert!(manifest.debug_locators.is_empty());
}

#[test]
fn old_manifest_conversion_sorts_and_dedups_themes() {
    let mut themes = BTreeMap::new();
    themes.insert(Arc::from("z"), rel_path_buf("themes/z.json"));
    themes.insert(Arc::from("a"), rel_path_buf("themes/a.json"));
    themes.insert(Arc::from("dup"), rel_path_buf("themes/a.json"));
    let old = OldExtensionManifest {
        name: "Old".to_string(),
        version: Arc::from("1.0.0"),
        description: None,
        repository: None,
        authors: vec![],
        themes,
        languages: BTreeMap::default(),
        grammars: BTreeMap::default(),
    };
    let manifest = manifest_from_old_manifest(old, "old");
    assert_eq!(
        manifest.themes,
        vec![rel_path_buf("themes/a.json"), rel_path_buf("themes/z.json")]
    );
}

#[test]
fn old_manifest_conversion_sorts_and_dedups_languages() {
    let mut languages = BTreeMap::new();
    languages.insert(Arc::from("z"), rel_path_buf("languages/z"));
    languages.insert(Arc::from("a"), rel_path_buf("languages/a"));
    languages.insert(Arc::from("dup"), rel_path_buf("languages/a"));
    let old = OldExtensionManifest {
        name: "Old".to_string(),
        version: Arc::from("1.0.0"),
        description: None,
        repository: None,
        authors: vec![],
        themes: BTreeMap::default(),
        languages,
        grammars: BTreeMap::default(),
    };
    let manifest = manifest_from_old_manifest(old, "old");
    assert_eq!(
        manifest.languages,
        vec![rel_path_buf("languages/a"), rel_path_buf("languages/z")]
    );
}

#[test]
fn old_manifest_conversion_maps_grammar_names() {
    let mut grammars = BTreeMap::new();
    grammars.insert(Arc::from("rust"), rel_path_buf("grammars/rust.wasm"));
    grammars.insert(Arc::from("toml"), rel_path_buf("grammars/toml.wasm"));
    let old = OldExtensionManifest {
        name: "Old".to_string(),
        version: Arc::from("1.0.0"),
        description: None,
        repository: None,
        authors: vec![],
        themes: BTreeMap::default(),
        languages: BTreeMap::default(),
        grammars,
    };
    let manifest = manifest_from_old_manifest(old, "old");
    assert_eq!(manifest.grammars.len(), 2);
    assert_eq!(manifest.grammars["rust"], GrammarManifestEntry::default());
    assert_eq!(manifest.grammars["toml"], GrammarManifestEntry::default());
}

#[test]
fn old_manifest_json_deserialization() {
    let old: OldExtensionManifest = serde_json::from_str(
        r#"{
            "name": "Old",
            "version": "1.0.0",
            "description": "Legacy",
            "themes": {"dark": "themes/dark.json"},
            "languages": {"rust": "languages/rust"},
            "grammars": {"rust": "grammars/rust.wasm"}
        }"#,
    )
    .unwrap();
    let manifest = manifest_from_old_manifest(old, "legacy");
    assert_eq!(manifest.id.as_ref(), "legacy");
    assert_eq!(manifest.description.as_deref(), Some("Legacy"));
    assert_eq!(manifest.themes, vec![rel_path_buf("themes/dark.json")]);
    assert_eq!(manifest.languages, vec![rel_path_buf("languages/rust")]);
    assert!(manifest.grammars.contains_key("rust"));
}

#[gpui::test]
async fn load_manifest_from_toml(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/extension");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": r#"
id = "loaded"
name = "Loaded"
version = "1.2.3"
schema_version = 1
"#
            }),
        )
        .await;
    let manifest = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap();
    assert_eq!(manifest.id.as_ref(), "loaded");
    assert_eq!(manifest.name, "Loaded");
    assert_eq!(manifest.version.as_ref(), "1.2.3");
}

#[gpui::test]
async fn load_manifest_rejects_dot_id(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/extension");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": r#"
id = ".compiled-components"
name = "Bad"
version = "1.0.0"
schema_version = 1
"#
            }),
        )
        .await;
    let error = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("invalid extension id"));
}

#[gpui::test]
async fn load_manifest_rejects_slash_id(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/extension");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": r#"
id = "../escape"
name = "Bad"
version = "1.0.0"
schema_version = 1
"#
            }),
        )
        .await;
    let error = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("invalid extension id"));
}

#[gpui::test]
async fn load_manifest_missing_files_errors(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/extension");
    fake_fs.insert_tree(extension_path, json!({})).await;
    let error = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("No extension manifest found"));
}

#[gpui::test]
async fn load_manifest_invalid_toml_errors(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/extension");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": "id = [not valid"
            }),
        )
        .await;
    let error = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Invalid extension.toml"));
}

#[gpui::test]
async fn load_manifest_from_legacy_json(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/legacy");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.json": r#"{
                    "name": "Legacy",
                    "version": "0.1.0",
                    "description": "Old format",
                    "themes": {"a": "themes/a.json"},
                    "grammars": {"rust": "grammars/rust.wasm"}
                }"#
            }),
        )
        .await;
    let manifest = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap();
    assert_eq!(manifest.id.as_ref(), "legacy");
    assert_eq!(manifest.name, "Legacy");
    assert_eq!(manifest.version.as_ref(), "0.1.0");
    assert_eq!(manifest.schema_version, SchemaVersion::ZERO);
    assert_eq!(manifest.themes, vec![rel_path_buf("themes/a.json")]);
    assert!(manifest.grammars.contains_key("rust"));
}

#[gpui::test]
async fn load_manifest_invalid_legacy_json_errors(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/legacy");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.json": r#"{"name": "Missing Version"}"#
            }),
        )
        .await;
    let error = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("invalid extension.json"));
}

#[gpui::test]
async fn load_manifest_prefers_toml_over_json(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/both");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": r#"
id = "toml-wins"
name = "Toml"
version = "2.0.0"
schema_version = 1
"#,
                "extension.json": r#"{"name": "Json", "version": "1.0.0"}"#
            }),
        )
        .await;
    let manifest = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap();
    assert_eq!(manifest.name, "Toml");
    assert_eq!(manifest.version.as_ref(), "2.0.0");
}

#[gpui::test]
async fn load_manifest_uses_directory_name_for_legacy_id(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/my-legacy-dir");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.json": r#"{"name": "Legacy", "version": "1.0.0"}"#
            }),
        )
        .await;
    let manifest = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap();
    assert_eq!(manifest.id.as_ref(), "my-legacy-dir");
}

#[gpui::test]
async fn load_manifest_full_features_parse(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let extension_path = Path::new("/full");
    fake_fs
        .insert_tree(
            extension_path,
            json!({
                "extension.toml": r#"
id = "full"
name = "Full"
version = "1.0.0"
schema_version = 1
authors = ["Alice"]
themes = ["themes/dark.json"]
languages = ["languages/rust"]
snippets = "snippets.json"

[grammars.rust]
repository = "https://example.com/rust"
rev = "abc"

[language_servers.rust-analyzer]
languages = ["Rust"]

[debug_adapters.lldb]
schema_path = "schemas/lldb.json"

[[capabilities]]
kind = "process:exec"
command = "cargo"
args = ["**"]
"#
            }),
        )
        .await;
    let manifest = ExtensionManifest::load(fake_fs, extension_path)
        .await
        .unwrap();
    assert_eq!(manifest.authors, vec!["Alice"]);
    assert!(manifest.provides().len() >= 4);
    assert!(manifest.allow_remote_load());
    assert!(manifest.allow_exec("cargo", &["check"]).is_ok());
}

#[gpui::test]
async fn load_manifest_in_directory_without_name_errors(cx: &mut gpui::TestAppContext) {
    let fake_fs = fs::FakeFs::new(cx.executor());
    let error = ExtensionManifest::load(fake_fs, Path::new("/"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("invalid extension name"));
}
