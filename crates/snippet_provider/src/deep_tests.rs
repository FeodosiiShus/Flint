use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use snippet::Snippet as ParsedSnippet;

use super::*;
use crate::format::{ListOrDirect, VsSnippetsFile};
use crate::registry::SnippetRegistry;

fn parse_file(json: &str) -> VsSnippetsFile {
    serde_json_lenient::from_str(json).expect("valid snippets fixture")
}

fn snippets(json: &str, path: &str) -> Vec<Arc<Snippet>> {
    file_to_snippets(parse_file(json), Path::new(path))
        .map(|result| result.expect("snippet should parse"))
        .collect()
}

fn snippet_cases(json: &str, path: &str) -> Vec<Result<Arc<Snippet>, anyhow::Error>> {
    file_to_snippets(parse_file(json), Path::new(path)).collect()
}

fn parsed(source: &str) -> ParsedSnippet {
    ParsedSnippet::parse(source)
        .unwrap_or_else(|error| panic!("failed to parse {source:?}: {error:#}"))
}

fn ranges_of(snippet: &ParsedSnippet) -> Vec<Vec<Range<isize>>> {
    snippet
        .tabstops
        .iter()
        .map(|tabstop| tabstop.ranges.to_vec())
        .collect()
}

fn choices_of(snippet: &ParsedSnippet) -> Vec<Option<Vec<String>>> {
    snippet
        .tabstops
        .iter()
        .map(|tabstop| tabstop.choices.clone())
        .collect()
}

macro_rules! snippet_case {
    ($name:ident, $json:literal, $path:literal, $snippet_name:literal, $body:literal, $prefix:expr, $description:expr) => {
        #[test]
        fn $name() {
            let snippets = snippets($json, $path);
            assert_eq!(snippets.len(), 1);
            let snippet = &snippets[0];
            let expected_prefix: Vec<String> = $prefix;
            let expected_description: Option<String> = $description;
            assert_eq!(snippet.name, $snippet_name);
            assert_eq!(snippet.body, $body);
            assert_eq!(snippet.prefix, expected_prefix);
            assert_eq!(snippet.description, expected_description);
        }
    };
}

macro_rules! bad_snippet_case {
    ($name:ident, $body:literal) => {
        #[test]
        fn $name() {
            let json = format!(
                "{{\"Bad\":{{\"body\":{}}}}}",
                serde_json::to_string($body).unwrap()
            );
            let results = snippet_cases(&json, "rust.json");
            assert_eq!(results.len(), 1);
            let error = results[0]
                .as_ref()
                .expect_err("snippet body should be rejected")
                .to_string();
            assert!(
                error.contains("Invalid snippet 'Bad' in \"rust.json\""),
                "unexpected error: {error}"
            );
            assert!(
                error.contains("failed to parse snippet"),
                "unexpected error: {error}"
            );
        }
    };
}

macro_rules! parsed_ranges_case {
    ($name:ident, $source:expr, $text:expr, $ranges:expr) => {
        #[test]
        fn $name() {
            let snippet = parsed($source);
            assert_eq!(snippet.text, $text);
            assert_eq!(ranges_of(&snippet), $ranges);
        }
    };
}

macro_rules! parsed_error_case {
    ($name:ident, $source:expr) => {
        #[test]
        fn $name() {
            assert!(
                ParsedSnippet::parse($source).is_err(),
                "expected {:?} to be rejected",
                $source
            );
        }
    };
}

#[test]
fn stem_snippets_is_global() {
    assert_eq!(file_stem_to_key("snippets"), None);
}

#[test]
fn stem_language_is_language_kind() {
    assert_eq!(file_stem_to_key("rust"), Some("rust".to_owned()));
}

#[test]
fn stem_keeps_case() {
    assert_eq!(
        file_stem_to_key("TypeScript"),
        Some("TypeScript".to_owned())
    );
}

#[test]
fn stem_keeps_dots_in_language_name() {
    assert_eq!(file_stem_to_key("vue.js"), Some("vue.js".to_owned()));
}

#[test]
fn stem_plural_snippets_is_not_global() {
    assert_eq!(file_stem_to_key("snippet"), Some("snippet".to_owned()));
}

#[test]
fn stem_empty_is_language_kind() {
    assert_eq!(file_stem_to_key(""), Some(String::new()));
}

snippet_case!(
    single_snippet_string_prefix,
    r#"{"Hello":{"prefix":"hello","body":"Hello, ${1:World}!","description":"Greets"}}"#,
    "rust.json",
    "Hello",
    "Hello, ${1:World}!",
    vec!["hello".to_owned()],
    Some("Greets".to_owned())
);

snippet_case!(
    single_snippet_prefix_list,
    r#"{"Log":{"prefix":["log","lg"],"body":"console.log($1)","description":"Logs"}}"#,
    "javascript.json",
    "Log",
    "console.log($1)",
    vec!["log".to_owned(), "lg".to_owned()],
    Some("Logs".to_owned())
);

snippet_case!(
    missing_prefix_falls_back_to_name,
    r#"{"Print Line":{"body":"println!($1)","description":"Prints"}}"#,
    "rust.json",
    "Print Line",
    "println!($1)",
    vec!["Print Line".to_owned()],
    Some("Prints".to_owned())
);

snippet_case!(
    missing_description_is_none,
    r#"{"Plain":{"prefix":"p","body":"plain"}}"#,
    "rust.json",
    "Plain",
    "plain",
    vec!["p".to_owned()],
    None
);

snippet_case!(
    empty_prefix_list_stays_empty,
    r#"{"Empty":{"prefix":[],"body":"x"}}"#,
    "rust.json",
    "Empty",
    "x",
    Vec::<String>::new(),
    None
);

snippet_case!(
    body_list_is_joined_with_newlines,
    r#"{"Block":{"prefix":"b","body":["fn ${1:name}() {","    $0","}"]}}"#,
    "rust.json",
    "Block",
    "fn ${1:name}() {\n    $0\n}",
    vec!["b".to_owned()],
    None
);

snippet_case!(
    description_list_is_joined_with_newlines,
    r#"{"Multi":{"prefix":"m","body":"x","description":["First line","Second line"]}}"#,
    "rust.json",
    "Multi",
    "x",
    vec!["m".to_owned()],
    Some("First line\nSecond line".to_owned())
);

snippet_case!(
    description_single_to_string,
    r#"{"Single":{"prefix":"s","body":"x","description":"Only line"}}"#,
    "python.json",
    "Single",
    "x",
    vec!["s".to_owned()],
    Some("Only line".to_owned())
);

snippet_case!(
    empty_body_is_valid,
    r#"{"Nothing":{"prefix":"n","body":""}}"#,
    "rust.json",
    "Nothing",
    "",
    vec!["n".to_owned()],
    None
);

snippet_case!(
    choice_placeholder_is_preserved_raw,
    r#"{"Type":{"prefix":"type","body":"type ${1|i32,u32|} = $2"}}"#,
    "rust.json",
    "Type",
    "type ${1|i32,u32|} = $2",
    vec!["type".to_owned()],
    None
);

snippet_case!(
    escaped_dollar_is_preserved_raw,
    r#"{"Schema":{"prefix":"schema","body":"\"\\$schema\": ${1:path}"}}"#,
    "json.json",
    "Schema",
    "\"\\$schema\": ${1:path}",
    vec!["schema".to_owned()],
    None
);

snippet_case!(
    nested_placeholders_are_preserved_raw,
    r#"{"For":{"prefix":"for","body":"for (${1:var ${2:i} = 0; $0}) {\n    $1\n}"}}"#,
    "javascript.json",
    "For",
    "for (${1:var ${2:i} = 0; $0}) {\n    $1\n}",
    vec!["for".to_owned()],
    None
);

snippet_case!(
    snippet_name_with_unicode,
    r#"{"Café ☕":{"prefix":"café","body":"café $1","description":"Unicode snippet"}}"#,
    "markdown.json",
    "Café ☕",
    "café $1",
    vec!["café".to_owned()],
    Some("Unicode snippet".to_owned())
);

snippet_case!(
    multiple_prefixes_with_spaces,
    r#"{"With Spaces":{"prefix":["a b"," c "],"body":"$1"}}"#,
    "rust.json",
    "With Spaces",
    "$1",
    vec!["a b".to_owned(), " c ".to_owned()],
    None
);

bad_snippet_case!(bare_dollar_is_rejected, "$");
bad_snippet_case!(dollar_followed_by_space_is_rejected, "$ ");
bad_snippet_case!(dollar_followed_by_letter_is_rejected, "$VAR");
bad_snippet_case!(dollar_followed_by_brace_letter_is_rejected, "${VAR}");
bad_snippet_case!(empty_placeholder_is_rejected, "${}");
bad_snippet_case!(unterminated_tabstop_is_rejected, "$1${");
bad_snippet_case!(unterminated_brace_tabstop_is_rejected, "${1");
bad_snippet_case!(unterminated_brace_placeholder_is_rejected, "${1:value");
bad_snippet_case!(unterminated_plain_placeholder_is_rejected, "${1:");
bad_snippet_case!(choice_without_closing_pipe_is_rejected, "${1|a,b}");
bad_snippet_case!(choice_unterminated_is_rejected, "${1|a,b");
bad_snippet_case!(choice_without_closing_brace_is_rejected, "${1|a,b|");
bad_snippet_case!(negative_tabstop_is_rejected, "${-1}");
bad_snippet_case!(non_numeric_tabstop_is_rejected, "${x:value}");
bad_snippet_case!(
    overflowing_tabstop_is_rejected,
    "$999999999999999999999999999999999999999"
);
bad_snippet_case!(bare_brace_placeholder_is_rejected, "${1:${2:x}");
bad_snippet_case!(choice_followed_by_text_is_rejected, "${1|a,b|tail}");

#[test]
fn invalid_snippet_error_names_snippet_and_source() {
    let results = snippet_cases(
        r#"{"Broken Snippet":{"prefix":"b","body":"$"}}"#,
        "/project/rust.json",
    );
    let message = results[0].as_ref().unwrap_err().to_string();
    assert!(message.contains("Invalid snippet 'Broken Snippet'"));
    assert!(message.contains("/project/rust.json"));
}

#[test]
fn invalid_body_is_err_while_valid_body_is_ok() {
    let results = snippet_cases(
        r#"{"Good":{"body":"ok $1"},"Bad":{"body":"${1"}}"#,
        "rust.json",
    );
    assert_eq!(results.len(), 2);
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
    let good = results
        .into_iter()
        .filter_map(Result::ok)
        .next()
        .expect("valid snippet");
    assert_eq!(good.name, "Good");
}

#[test]
fn empty_snippet_file_yields_no_snippets() {
    assert!(snippets("{}", "rust.json").is_empty());
}

#[test]
fn multiple_snippets_are_all_returned() {
    let parsed = snippets(
        r#"{"One":{"prefix":"one","body":"1"},"Two":{"prefix":"two","body":"2"},"Three":{"prefix":"three","body":"3"}}"#,
        "rust.json",
    );
    assert_eq!(parsed.len(), 3);
    let mut names: Vec<_> = parsed.iter().map(|snippet| snippet.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["One", "Three", "Two"]);
}

#[test]
fn multiple_snippets_preserve_each_body_and_prefix() {
    let parsed = snippets(
        r#"{"Alpha":{"prefix":"a","body":"alpha $1"},"Beta":{"prefix":["b","beta"],"body":["beta","$0"]}}"#,
        "rust.json",
    );
    let alpha = parsed
        .iter()
        .find(|snippet| snippet.name == "Alpha")
        .unwrap();
    let beta = parsed
        .iter()
        .find(|snippet| snippet.name == "Beta")
        .unwrap();
    assert_eq!(alpha.prefix, vec!["a".to_owned()]);
    assert_eq!(alpha.body, "alpha $1");
    assert_eq!(beta.prefix, vec!["b".to_owned(), "beta".to_owned()]);
    assert_eq!(beta.body, "beta\n$0");
}

#[test]
fn list_or_direct_single_converts_to_one_element() {
    assert_eq!(
        Vec::<String>::from(ListOrDirect::Single("x".into())),
        vec!["x".to_owned()]
    );
}

#[test]
fn list_or_direct_list_converts_to_same_elements() {
    assert_eq!(
        Vec::<String>::from(ListOrDirect::List(vec!["a".into(), "b".into()])),
        vec!["a".to_owned(), "b".to_owned()]
    );
}

#[test]
fn list_or_direct_empty_list_converts_to_empty() {
    assert!(Vec::<String>::from(ListOrDirect::List(Vec::new())).is_empty());
}

#[test]
fn list_or_direct_display_single() {
    assert_eq!(ListOrDirect::Single("value".into()).to_string(), "value");
}

#[test]
fn list_or_direct_display_list_joins_with_newline() {
    assert_eq!(
        ListOrDirect::List(vec!["first".into(), "second".into(), "third".into()]).to_string(),
        "first\nsecond\nthird"
    );
}

#[test]
fn list_or_direct_display_empty_list_is_empty() {
    assert_eq!(ListOrDirect::List(Vec::new()).to_string(), "");
}

#[test]
fn list_or_direct_deserializes_single_string() {
    let value: ListOrDirect = serde_json_lenient::from_str(r#""abc""#).unwrap();
    assert_eq!(Vec::<String>::from(value), vec!["abc".to_owned()]);
}

#[test]
fn list_or_direct_deserializes_array() {
    let value: ListOrDirect = serde_json_lenient::from_str(r#"["a","b"]"#).unwrap();
    assert_eq!(
        Vec::<String>::from(value),
        vec!["a".to_owned(), "b".to_owned()]
    );
}

#[test]
fn list_or_direct_rejects_object() {
    assert!(serde_json_lenient::from_str::<ListOrDirect>(r#"{"a":1}"#).is_err());
}

#[test]
fn list_or_direct_rejects_number() {
    assert!(serde_json_lenient::from_str::<ListOrDirect>("42").is_err());
}

#[test]
fn snippet_file_rejects_missing_body() {
    assert!(serde_json_lenient::from_str::<VsSnippetsFile>(r#"{"Name":{"prefix":"p"}}"#).is_err());
}

#[test]
fn snippet_file_accepts_minimal_body() {
    let file = parse_file(r#"{"Name":{"body":"x"}}"#);
    assert_eq!(file.snippets.len(), 1);
    let snippet = &file.snippets["Name"];
    assert_eq!(snippet.body.to_string(), "x");
    assert!(snippet.prefix.is_none());
    assert!(snippet.description.is_none());
}

#[test]
fn snippet_file_accepts_trailing_commas_in_lenient_json() {
    let file = parse_file(r#"{"One":{"body":"1",},"Two":{"body":"2"},}"#);
    assert_eq!(file.snippets.len(), 2);
}

#[test]
fn snippet_file_reads_direct_descriptions() {
    let file = parse_file(r#"{"Name":{"body":"x","description":"desc"}}"#);
    assert_eq!(
        file.snippets["Name"]
            .description
            .as_ref()
            .unwrap()
            .to_string(),
        "desc"
    );
}

#[test]
fn snippet_schema_has_object_root() {
    let schema = VsSnippetsFile::generate_json_schema();
    assert_eq!(schema["type"], "object");
}

#[test]
fn snippet_schema_additional_properties_is_object() {
    let schema = VsSnippetsFile::generate_json_schema();
    assert!(schema["additionalProperties"].is_object());
}

#[test]
fn snippet_schema_mentions_snippet_fields() {
    let schema = VsSnippetsFile::generate_json_schema().to_string();
    assert!(schema.contains("prefix"));
    assert!(schema.contains("body"));
    assert!(schema.contains("description"));
}

#[test]
fn registry_register_and_get_single_language_snippet() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(
            Path::new("rust.json"),
            r#"{"Hello":{"prefix":"hello","body":"Hello $1"}}"#,
        )
        .unwrap();
    let found = registry.get_snippets(&Some("rust".into()));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Hello");
    assert_eq!(found[0].body, "Hello $1");
}

#[test]
fn registry_register_global_snippet_is_stored_under_none() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("snippets.json"), r#"{"Global":{"body":"g"}}"#)
        .unwrap();
    assert_eq!(registry.get_snippets(&None).len(), 1);
    assert!(registry.get_snippets(&Some("snippets".into())).is_empty());
}

#[test]
fn registry_unknown_language_returns_empty() {
    let registry = SnippetRegistry::new();
    assert!(registry.get_snippets(&Some("haskell".into())).is_empty());
    assert!(registry.get_snippets(&None).is_empty());
}

#[test]
fn registry_invalid_json_returns_error() {
    let registry = SnippetRegistry::new();
    assert!(
        registry
            .register_snippets(Path::new("rust.json"), "{ not json")
            .is_err()
    );
}

#[test]
fn registry_missing_body_returns_error() {
    let registry = SnippetRegistry::new();
    assert!(
        registry
            .register_snippets(Path::new("rust.json"), r#"{"NoBody":{"prefix":"n"}}"#)
            .is_err()
    );
}

#[test]
fn registry_invalid_snippet_body_is_filtered_out() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"Bad":{"body":"$"}}"#)
        .unwrap();
    assert!(registry.get_snippets(&Some("rust".into())).is_empty());
}

#[test]
fn registry_keeps_valid_snippets_when_one_body_is_invalid() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(
            Path::new("rust.json"),
            r#"{"Good":{"body":"ok $1"},"Bad":{"body":"${1"}}"#,
        )
        .unwrap();
    let found = registry.get_snippets(&Some("rust".into()));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Good");
}

#[test]
fn registry_registering_same_file_twice_extends_snippets() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"One":{"body":"1"}}"#)
        .unwrap();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"Two":{"body":"2"}}"#)
        .unwrap();
    assert_eq!(registry.get_snippets(&Some("rust".into())).len(), 2);
}

#[test]
fn registry_keeps_languages_isolated() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"Rust":{"body":"r"}}"#)
        .unwrap();
    registry
        .register_snippets(Path::new("python.json"), r#"{"Python":{"body":"p"}}"#)
        .unwrap();
    assert_eq!(registry.get_snippets(&Some("rust".into()))[0].name, "Rust");
    assert_eq!(
        registry.get_snippets(&Some("python".into()))[0].name,
        "Python"
    );
}

#[test]
fn registry_trailing_commas_are_accepted() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"One":{"body":"1",},}"#)
        .unwrap();
    assert_eq!(registry.get_snippets(&Some("rust".into())).len(), 1);
}

#[test]
fn registry_get_snippets_returns_cloned_arcs() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("rust.json"), r#"{"One":{"body":"1"}}"#)
        .unwrap();
    let first = registry.get_snippets(&Some("rust".into()));
    let second = registry.get_snippets(&Some("rust".into()));
    assert!(Arc::ptr_eq(&first[0], &second[0]));
}

#[test]
fn registry_path_without_extension_uses_filename_as_kind() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(Path::new("ruby"), r#"{"One":{"body":"1"}}"#)
        .unwrap();
    assert_eq!(registry.get_snippets(&Some("ruby".into())).len(), 1);
}

#[test]
fn registry_nested_global_path_is_stored_globally() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(
            Path::new("/home/user/.config/zed/snippets/snippets.json"),
            r#"{"Global":{"body":"1"}}"#,
        )
        .unwrap();
    assert_eq!(registry.get_snippets(&None).len(), 1);
}

#[test]
fn registry_preserves_prefix_and_description_metadata() {
    let registry = SnippetRegistry::new();
    registry
        .register_snippets(
            Path::new("rust.json"),
            r#"{"Fn":{"prefix":["fn","func"],"body":"fn $1","description":"Defines function"}}"#,
        )
        .unwrap();
    let found = &registry.get_snippets(&Some("rust".into()))[0];
    assert_eq!(found.prefix, vec!["fn".to_owned(), "func".to_owned()]);
    assert_eq!(found.description.as_deref(), Some("Defines function"));
}

#[gpui::test]
fn provider_returns_language_specific_snippets(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let mut provider = SnippetProvider {
        fs: fs.clone(),
        snippets: Default::default(),
        watch_tasks: Vec::new(),
    };
    let snippet = Arc::new(Snippet {
        prefix: vec!["p".into()],
        body: "body".into(),
        description: None,
        name: "Snippet".into(),
    });
    provider.add_snippet_for_test(
        Some("rust".into()),
        Path::new("/project/rust.json").to_path_buf(),
        vec![snippet],
    );
    cx.update(|cx| {
        assert_eq!(provider.snippets_for(Some("rust".into()), cx).len(), 1);
        assert!(provider.snippets_for(Some("python".into()), cx).is_empty());
    });
}

#[gpui::test]
fn provider_language_lookup_includes_global_snippets(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let mut provider = SnippetProvider {
        fs: fs.clone(),
        snippets: Default::default(),
        watch_tasks: Vec::new(),
    };
    provider.add_snippet_for_test(
        Some("rust".into()),
        Path::new("/project/rust.json").to_path_buf(),
        vec![Arc::new(Snippet {
            prefix: vec![],
            body: "rust".into(),
            description: None,
            name: "RustOnly".into(),
        })],
    );
    provider.add_snippet_for_test(
        None,
        Path::new("/project/snippets.json").to_path_buf(),
        vec![Arc::new(Snippet {
            prefix: vec![],
            body: "global".into(),
            description: None,
            name: "GlobalOnly".into(),
        })],
    );
    cx.update(|cx| {
        let rust = provider.snippets_for(Some("rust".into()), cx);
        assert_eq!(rust.len(), 2);
        let global = provider.snippets_for(None, cx);
        assert_eq!(global.len(), 1);
        assert_eq!(global[0].name, "GlobalOnly");
    });
}

#[gpui::test]
fn provider_orders_snippets_by_file_path(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let mut provider = SnippetProvider {
        fs: fs.clone(),
        snippets: Default::default(),
        watch_tasks: Vec::new(),
    };
    for (path, name) in [
        ("/project/z.json", "Z"),
        ("/project/a.json", "A"),
        ("/project/m.json", "M"),
    ] {
        provider.add_snippet_for_test(
            Some("rust".into()),
            Path::new(path).to_path_buf(),
            vec![Arc::new(Snippet {
                prefix: vec![],
                body: name.into(),
                description: None,
                name: name.into(),
            })],
        );
    }
    cx.update(|cx| {
        let names: Vec<_> = provider
            .snippets_for(Some("rust".into()), cx)
            .into_iter()
            .map(|snippet| snippet.name.clone())
            .collect();
        assert_eq!(names, ["A", "M", "Z"]);
    });
}

#[gpui::test]
fn provider_registry_snippets_are_merged_into_lookup(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let provider = cx.update(|cx| {
        SnippetRegistry::init_global(cx);
        SnippetRegistry::global(cx)
            .register_snippets(
                Path::new("python.json"),
                r#"{"FromRegistry":{"body":"registry $1"}}"#,
            )
            .unwrap();
        let mut provider = SnippetProvider {
            fs: fs.clone(),
            snippets: Default::default(),
            watch_tasks: Vec::new(),
        };
        let snippet = Arc::new(Snippet {
            prefix: vec![],
            body: "local".into(),
            description: None,
            name: "Local".into(),
        });
        provider.add_snippet_for_test(
            Some("python".into()),
            Path::new("/project/py.json").to_path_buf(),
            vec![snippet],
        );
        provider
    });
    cx.update(|cx| {
        let names: Vec<_> = provider
            .snippets_for(Some("python".into()), cx)
            .into_iter()
            .map(|snippet| snippet.name.clone())
            .collect();
        assert!(names.contains(&"Local".to_owned()));
        assert!(names.contains(&"FromRegistry".to_owned()));
    });
}

#[gpui::test]
fn provider_without_registry_global_just_returns_local_snippets(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let provider = SnippetProvider {
        fs: fs.clone(),
        snippets: Default::default(),
        watch_tasks: Vec::new(),
    };
    let mut provider = provider;
    provider.add_snippet_for_test(
        Some("ruby".into()),
        Path::new("/project/ruby.json").to_path_buf(),
        vec![Arc::new(Snippet {
            prefix: vec![],
            body: "ruby".into(),
            description: None,
            name: "Ruby".into(),
        })],
    );
    cx.update(|cx| {
        assert_eq!(provider.snippets_for(Some("ruby".into()), cx).len(), 1);
    });
}

#[gpui::test]
fn provider_unknown_language_without_globals_is_empty(cx: &mut gpui::TestAppContext) {
    let fs: std::sync::Arc<dyn fs::Fs> = fs::FakeFs::new(cx.background_executor.clone());
    let provider = SnippetProvider {
        fs: fs.clone(),
        snippets: Default::default(),
        watch_tasks: Vec::new(),
    };
    cx.update(|cx| {
        assert!(provider.snippets_for(Some("cobol".into()), cx).is_empty());
    });
}

parsed_ranges_case!(
    parse_plain_text,
    "one-two-three",
    "one-two-three",
    vec![vec![13..13]]
);
parsed_ranges_case!(parse_empty_snippet, "", "", vec![vec![0..0]]);
parsed_ranges_case!(
    parse_single_tabstop,
    "one$1two",
    "onetwo",
    vec![vec![3..3], vec![6..6]]
);
parsed_ranges_case!(
    parse_final_character_tabstop,
    "a$0b",
    "ab",
    vec![vec![1..1]]
);
parsed_ranges_case!(parse_only_final_tabstop, "$0", "", vec![vec![0..0]]);
parsed_ranges_case!(
    parse_sequential_tabstops,
    "a$1b$2c",
    "abc",
    vec![vec![1..1], vec![2..2], vec![3..3]]
);
parsed_ranges_case!(
    parse_repeated_tabstop,
    "one$1two$1three",
    "onetwothree",
    vec![vec![3..3, 6..6], vec![11..11]]
);
parsed_ranges_case!(
    parse_tabstops_sort_numerically,
    "one$2two$1three",
    "onetwothree",
    vec![vec![6..6], vec![3..3], vec![11..11]]
);
parsed_ranges_case!(
    parse_default_placeholder,
    "one${1:two}three",
    "onetwothree",
    vec![vec![3..6], vec![11..11]]
);
parsed_ranges_case!(
    parse_empty_placeholder,
    "a${1:}b",
    "ab",
    vec![vec![1..1], vec![2..2]]
);
parsed_ranges_case!(
    parse_multi_digit_tabstops,
    "one$123-$99-two",
    "one--two",
    vec![vec![4..4], vec![3..3], vec![8..8]]
);
parsed_ranges_case!(
    parse_tabstop_at_end_does_not_add_extra,
    "foo.$1",
    "foo.",
    vec![vec![4..4]]
);
parsed_ranges_case!(
    parse_explicit_final_tabstop,
    "<div class=\"$1\">$0</div>",
    "<div class=\"\"></div>",
    vec![vec![12..12], vec![14..14]]
);
parsed_ranges_case!(
    parse_final_tabstop_before_other,
    "a$0b$1c",
    "abc",
    vec![vec![2..2], vec![1..1]]
);
parsed_ranges_case!(
    parse_nested_same_tabstop,
    "a${1:${1:nested}}b",
    "anestedb",
    vec![vec![1..7, 1..7], vec![8..8]]
);
parsed_ranges_case!(
    parse_outer_and_inner_placeholder,
    "${1:${2:a}${3:b}}",
    "ab",
    vec![vec![0..2], vec![0..1], vec![1..2], vec![2..2]]
);
parsed_ranges_case!(
    parse_nested_default_inside_text,
    "${1:x${2:y}} $2",
    "xy ",
    vec![vec![0..2], vec![1..2, 3..3], vec![3..3]]
);
parsed_ranges_case!(
    parse_escaped_dollar_not_tabstop,
    r"\$1",
    "$1",
    vec![vec![2..2]]
);
parsed_ranges_case!(
    parse_escaped_backslash_before_tabstop,
    r"\\$1",
    "\\",
    vec![vec![1..1]]
);
parsed_ranges_case!(
    parse_escaped_closing_brace,
    "\\{a\\}",
    "\\{a}",
    vec![vec![4..4]]
);
parsed_ranges_case!(
    parse_non_escapable_backslash,
    r"a\b",
    r"a\b",
    vec![vec![3..3]]
);
parsed_ranges_case!(
    parse_unmatched_closing_brace_is_text,
    "a}b",
    "a}b",
    vec![vec![3..3]]
);
parsed_ranges_case!(
    parse_escaped_closing_brace_in_placeholder,
    r"${1:a\}b}",
    "a}b",
    vec![vec![0..3], vec![3..3]]
);
parsed_ranges_case!(
    parse_nested_repeated_placeholders,
    "for (${1:var ${2:i} = 0; ${2:i} < ${3:${4:array}.length}; ${2:i}++}) {$0}",
    "for (var i = 0; i < array.length; i++) {}",
    vec![
        vec![5..37],
        vec![9..10, 16..17, 34..35],
        vec![20..32],
        vec![20..25],
        vec![40..40]
    ]
);
parsed_ranges_case!(
    parse_tail_backslash_is_literal,
    "a\\",
    "a\\",
    vec![vec![2..2]]
);

#[test]
fn parse_choice_placeholder_keeps_default_text() {
    let snippet = parsed("type ${1|i32, u32|} = $2");
    assert_eq!(snippet.text, "type i32 = ");
    assert_eq!(ranges_of(&snippet), vec![vec![5..8], vec![11..11]]);
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["i32".to_owned(), " u32".to_owned()]), None]
    );
}

#[test]
fn parse_single_choice_without_commas() {
    let snippet = parsed("${1|only|}");
    assert_eq!(snippet.text, "only");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["only".to_owned()]), None]
    );
}

#[test]
fn parse_choice_with_escaped_comma_and_pipe() {
    let snippet = parsed(r"${1|a\,b,c\|d|}");
    assert_eq!(snippet.text, "a,b");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["a,b".to_owned(), "c|d".to_owned()]), None]
    );
}

#[test]
fn parse_choice_with_escaped_backslash() {
    let snippet = parsed(r"${1|a\\b,c|}");
    assert_eq!(snippet.text, r"a\b");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec![r"a\b".to_owned(), "c".to_owned()]), None]
    );
}

#[test]
fn parse_choice_with_escaped_braces_mirrors_existing_behavior() {
    let snippet = parsed(r"${1|\$\{1\|one\,two\,tree\|\}|}");
    assert_eq!(snippet.text, "${1|one,two,tree|}");
    assert_eq!(ranges_of(&snippet), vec![vec![0..18], vec![18..18]]);
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["${1|one,two,tree|}".to_owned()]), None]
    );
}

#[test]
fn parse_choice_with_unicode_values() {
    let snippet = parsed("${1|α,β,γ|}");
    assert_eq!(snippet.text, "α");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["α".into(), "β".into(), "γ".into()]), None]
    );
}

#[test]
fn parse_choice_ranges_cover_byte_offsets() {
    let snippet = parsed("${1|é,ü|}");
    let first = snippet.text.len() as isize;
    assert_eq!(
        ranges_of(&snippet),
        vec![vec![0..first], vec![first..first]]
    );
}

#[test]
fn parse_choice_with_colon_in_choice() {
    let snippet = parsed("${1|http://,https://|}");
    assert_eq!(snippet.text, "http://");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["http://".into(), "https://".into()]), None]
    );
}

#[test]
fn parse_choice_containing_dollar() {
    let snippet = parsed(r"${1|a$b,c|}");
    assert_eq!(snippet.text, "a$b");
}

#[test]
fn parse_choice_with_empty_non_default_value() {
    let snippet = parsed("${1|one,,three|}");
    assert_eq!(snippet.text, "one");
    assert_eq!(
        choices_of(&snippet),
        vec![Some(vec!["one".into(), "".into(), "three".into()]), None]
    );
}

parsed_error_case!(error_bare_dollar, "$");
parsed_error_case!(error_dollar_space, "$ ");
parsed_error_case!(error_dollar_word, "$word");
parsed_error_case!(error_brace_word, "${word}");
parsed_error_case!(error_empty_braces, "${}");
parsed_error_case!(error_open_brace_number, "${1");
parsed_error_case!(error_open_placeholder, "${1:value");
parsed_error_case!(error_choice_no_pipe, "${1|a,b}");
parsed_error_case!(error_choice_open_pipe, "${1|a,b");
parsed_error_case!(error_choice_no_brace, "${1|a,b|");
parsed_error_case!(error_negative_index, "${-1}");
parsed_error_case!(error_word_index, "${x:value}");
parsed_error_case!(error_huge_index, "$99999999999999999999999999999999999");

#[test]
fn error_choice_followed_by_text_reports_closing_brace() {
    let error = format!("{:#}", ParsedSnippet::parse("${1|a,b|c}").unwrap_err());
    assert!(error.contains("expected a closing brace"));
}

#[test]
fn error_choice_missing_pipe_mentions_pipe() {
    let error = format!("{:#}", ParsedSnippet::parse("${1|a,b}").unwrap_err());
    assert!(error.contains("closing pipe-character"));
}

#[test]
fn error_non_numeric_tabstop_mentions_integer() {
    let error = format!("{:#}", ParsedSnippet::parse("${1:${x}}").unwrap_err());
    assert!(error.contains("expected an integer"));
}

#[test]
fn parse_default_text_may_contain_colons() {
    let snippet = parsed("${1:a:b:c}");
    assert_eq!(snippet.text, "a:b:c");
}

#[test]
fn parse_default_text_may_contain_pipes() {
    let snippet = parsed("${1:a|b}");
    assert_eq!(snippet.text, "a|b");
}

#[test]
fn parse_default_text_may_contain_commas() {
    let snippet = parsed("${1:a,b}");
    assert_eq!(snippet.text, "a,b");
}

#[test]
fn parse_escaped_dollar_inside_placeholder() {
    let snippet = parsed(r"${1:\$HOME}");
    assert_eq!(snippet.text, "$HOME");
}

#[test]
fn parse_escaped_backslash_inside_placeholder() {
    let snippet = parsed(r"${1:a\\b}");
    assert_eq!(snippet.text, r"a\b");
}

#[test]
fn parse_multiline_text_preserves_newlines() {
    let snippet = parsed("line one\nline two\n");
    assert_eq!(snippet.text, "line one\nline two\n");
    assert_eq!(ranges_of(&snippet), vec![vec![18..18]]);
}

#[test]
fn parse_tabs_are_not_converted_to_spaces() {
    let snippet = parsed("fn main() {\n\t$0\n}");
    assert_eq!(snippet.text, "fn main() {\n\t\n}");
    assert_eq!(ranges_of(&snippet), vec![vec![13..13]]);
}

#[gpui::test]
async fn deleted_snippet_file_is_no_longer_offered(cx: &mut gpui::TestAppContext) {
    let fs = fs::FakeFs::new(cx.background_executor.clone());
    let directory = Path::new("/snippets");
    fs.insert_tree(
        directory,
        serde_json::json!({ "rust.json": r#"{"Fn": {"prefix": "fn", "body": "fn $1"}}"# }),
    )
    .await;
    let provider = cx.update(|cx| {
        SnippetProvider::new(
            fs.clone(),
            std::collections::BTreeSet::from([directory.to_path_buf()]),
            cx,
        )
    });
    let offered = |language: &str, cx: &mut gpui::TestAppContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        provider.read_with(cx, |provider, cx| {
            provider.snippets_for(Some(language.into()), cx).len()
        })
    };
    assert_eq!(offered("rust", cx), 1);

    fs.rename(
        &directory.join("rust.json"),
        &directory.join("ruby.json"),
        fs::RenameOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!((offered("rust", cx), offered("ruby", cx)), (0, 1));

    fs.remove_file(&directory.join("ruby.json"), fs::RemoveOptions::default())
        .await
        .unwrap();
    assert_eq!(offered("ruby", cx), 0);
}
