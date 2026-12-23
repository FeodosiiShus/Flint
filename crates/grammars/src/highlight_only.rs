//! Languages that only get syntax highlighting: their grammars and most of their queries come from
//! crates, and there is no language server or other tooling for them.

use std::{borrow::Cow, sync::LazyLock};

use language_core::{QueryFile, QueryFileContents};

struct HighlightOnlyGrammar {
    name: &'static str,
    language: tree_sitter::Language,
    /// Concatenated in order, for grammars that build on another one.
    highlights: &'static [&'static str],
    injections: &'static str,
}

static GRAMMARS: LazyLock<Vec<HighlightOnlyGrammar>> = LazyLock::new(|| {
    vec![
        HighlightOnlyGrammar {
            name: "awk",
            language: arborium_awk::language().into(),
            highlights: &[arborium_awk::HIGHLIGHTS_QUERY],
            injections: arborium_awk::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "batch",
            language: arborium_batch::language().into(),
            highlights: &[arborium_batch::HIGHLIGHTS_QUERY],
            injections: arborium_batch::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "caddy",
            language: arborium_caddy::language().into(),
            highlights: &[arborium_caddy::HIGHLIGHTS_QUERY],
            injections: arborium_caddy::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "clojure",
            language: arborium_clojure::language().into(),
            highlights: &[arborium_clojure::HIGHLIGHTS_QUERY],
            injections: arborium_clojure::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "cmake",
            language: arborium_cmake::language().into(),
            highlights: &[arborium_cmake::HIGHLIGHTS_QUERY],
            injections: arborium_cmake::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "cpp",
            language: tree_sitter_cpp::LANGUAGE.into(),
            highlights: &[
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY,
            ],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "csharp",
            language: arborium_c_sharp::language().into(),
            highlights: &[arborium_c_sharp::HIGHLIGHTS_QUERY],
            injections: arborium_c_sharp::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "dart",
            language: arborium_dart::language().into(),
            highlights: &[arborium_dart::HIGHLIGHTS_QUERY],
            injections: arborium_dart::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "dockerfile",
            language: arborium_dockerfile::language().into(),
            highlights: &[arborium_dockerfile::HIGHLIGHTS_QUERY],
            injections: arborium_dockerfile::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "elixir",
            language: arborium_elixir::language().into(),
            highlights: &[arborium_elixir::HIGHLIGHTS_QUERY],
            injections: arborium_elixir::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "erlang",
            language: arborium_erlang::language().into(),
            highlights: &[arborium_erlang::HIGHLIGHTS_QUERY],
            injections: arborium_erlang::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "fish",
            language: arborium_fish::language().into(),
            highlights: &[arborium_fish::HIGHLIGHTS_QUERY],
            injections: arborium_fish::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "gitattributes",
            language: arborium_gitattributes::language().into(),
            highlights: &[arborium_gitattributes::HIGHLIGHTS_QUERY],
            injections: arborium_gitattributes::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "graphql",
            language: arborium_graphql::language().into(),
            highlights: &[arborium_graphql::HIGHLIGHTS_QUERY],
            injections: arborium_graphql::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "groovy",
            language: arborium_groovy::language().into(),
            highlights: &[arborium_groovy::HIGHLIGHTS_QUERY],
            injections: arborium_groovy::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "hcl",
            language: arborium_hcl::language().into(),
            highlights: &[arborium_hcl::HIGHLIGHTS_QUERY],
            injections: arborium_hcl::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "html",
            language: tree_sitter_html::LANGUAGE.into(),
            highlights: &[tree_sitter_html::HIGHLIGHTS_QUERY],
            injections: tree_sitter_html::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "ini",
            language: arborium_ini::language().into(),
            highlights: &[arborium_ini::HIGHLIGHTS_QUERY],
            injections: arborium_ini::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "java",
            language: tree_sitter_java::LANGUAGE.into(),
            highlights: &[tree_sitter_java::HIGHLIGHTS_QUERY],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "jinja2",
            language: arborium_jinja2::language().into(),
            highlights: &[arborium_jinja2::HIGHLIGHTS_QUERY],
            injections: arborium_jinja2::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "jq",
            language: arborium_jq::language().into(),
            highlights: &[arborium_jq::HIGHLIGHTS_QUERY],
            injections: arborium_jq::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "just",
            language: arborium_just::language().into(),
            highlights: &[arborium_just::HIGHLIGHTS_QUERY],
            injections: arborium_just::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "kdl",
            language: arborium_kdl::language().into(),
            highlights: &[arborium_kdl::HIGHLIGHTS_QUERY],
            injections: arborium_kdl::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "kotlin",
            language: arborium_kotlin::language().into(),
            highlights: &[arborium_kotlin::HIGHLIGHTS_QUERY],
            injections: arborium_kotlin::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "less",
            language: tree_sitter_less::language(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "lua",
            language: arborium_lua::language().into(),
            highlights: &[arborium_lua::HIGHLIGHTS_QUERY],
            injections: arborium_lua::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "make",
            language: arborium_make::language().into(),
            highlights: &[arborium_make::HIGHLIGHTS_QUERY],
            injections: arborium_make::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "meson",
            language: arborium_meson::language().into(),
            highlights: &[arborium_meson::HIGHLIGHTS_QUERY],
            injections: arborium_meson::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "nginx",
            language: tree_sitter_nginx::LANGUAGE.into(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "ninja",
            language: arborium_ninja::language().into(),
            highlights: &[arborium_ninja::HIGHLIGHTS_QUERY],
            injections: arborium_ninja::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "nix",
            language: arborium_nix::language().into(),
            highlights: &[arborium_nix::HIGHLIGHTS_QUERY],
            injections: arborium_nix::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "objc",
            language: tree_sitter_objc::LANGUAGE.into(),
            highlights: &[
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_objc::HIGHLIGHTS_QUERY,
            ],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "perl",
            language: arborium_perl::language().into(),
            highlights: &[arborium_perl::HIGHLIGHTS_QUERY],
            injections: arborium_perl::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "php",
            language: arborium_php::language().into(),
            highlights: &[arborium_php::HIGHLIGHTS_QUERY],
            injections: arborium_php::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "powershell",
            language: arborium_powershell::language().into(),
            highlights: &[arborium_powershell::HIGHLIGHTS_QUERY],
            injections: arborium_powershell::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "prisma",
            language: tree_sitter_prisma_io::LANGUAGE.into(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "proto",
            language: arborium_proto::language().into(),
            highlights: &[arborium_proto::HIGHLIGHTS_QUERY],
            injections: arborium_proto::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "r",
            language: arborium_r::language().into(),
            highlights: &[arborium_r::HIGHLIGHTS_QUERY],
            injections: arborium_r::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "rego",
            language: arborium_rego::language().into(),
            highlights: &[arborium_rego::HIGHLIGHTS_QUERY],
            injections: arborium_rego::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "ron",
            language: arborium_ron::language().into(),
            highlights: &[arborium_ron::HIGHLIGHTS_QUERY],
            injections: arborium_ron::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "ruby",
            language: arborium_ruby::language().into(),
            highlights: &[arborium_ruby::HIGHLIGHTS_QUERY],
            injections: arborium_ruby::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "scala",
            language: arborium_scala::language().into(),
            highlights: &[arborium_scala::HIGHLIGHTS_QUERY],
            injections: arborium_scala::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "scss",
            language: tree_sitter_scss::language(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "solidity",
            language: arborium_solidity::language().into(),
            highlights: &[arborium_solidity::HIGHLIGHTS_QUERY],
            injections: arborium_solidity::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "sql",
            language: arborium_sql::language().into(),
            highlights: &[arborium_sql::HIGHLIGHTS_QUERY],
            injections: arborium_sql::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "ssh_config",
            language: arborium_ssh_config::language().into(),
            highlights: &[arborium_ssh_config::HIGHLIGHTS_QUERY],
            injections: arborium_ssh_config::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "starlark",
            language: arborium_starlark::language().into(),
            highlights: &[arborium_starlark::HIGHLIGHTS_QUERY],
            injections: arborium_starlark::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "svelte",
            language: tree_sitter_svelte_ng::LANGUAGE.into(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "swift",
            language: arborium_swift::language().into(),
            highlights: &[arborium_swift::HIGHLIGHTS_QUERY],
            injections: arborium_swift::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "textproto",
            language: arborium_textproto::language().into(),
            highlights: &[arborium_textproto::HIGHLIGHTS_QUERY],
            injections: arborium_textproto::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "thrift",
            language: arborium_thrift::language().into(),
            highlights: &[arborium_thrift::HIGHLIGHTS_QUERY],
            injections: arborium_thrift::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "toml",
            language: arborium_toml::language().into(),
            highlights: &[arborium_toml::HIGHLIGHTS_QUERY],
            injections: arborium_toml::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "typst",
            language: arborium_typst::language().into(),
            highlights: &[arborium_typst::HIGHLIGHTS_QUERY],
            injections: arborium_typst::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "vim",
            language: arborium_vim::language().into(),
            highlights: &[arborium_vim::HIGHLIGHTS_QUERY],
            injections: arborium_vim::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "vue",
            language: tree_sitter_vue_next::LANGUAGE.into(),
            highlights: &[],
            injections: "",
        },
        HighlightOnlyGrammar {
            name: "wit",
            language: arborium_wit::language().into(),
            highlights: &[arborium_wit::HIGHLIGHTS_QUERY],
            injections: arborium_wit::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "xml",
            language: arborium_xml::language().into(),
            highlights: &[arborium_xml::HIGHLIGHTS_QUERY],
            injections: arborium_xml::INJECTIONS_QUERY,
        },
        HighlightOnlyGrammar {
            name: "zig",
            language: arborium_zig::language().into(),
            highlights: &[arborium_zig::HIGHLIGHTS_QUERY],
            injections: arborium_zig::INJECTIONS_QUERY,
        },
    ]
});

/// Grammar names are prefixed so that they never hide the grammar of an extension that takes the
/// place of one of these languages: its queries only fit its own grammar.
pub(crate) fn native_grammars() -> impl Iterator<Item = (String, tree_sitter::Language)> {
    GRAMMARS.iter().map(|grammar| {
        (
            format!("builtin-{}", grammar.name),
            grammar.language.clone(),
        )
    })
}

/// The queries that the grammar's crate provides, and a brackets query for the bracket tokens the
/// grammar has. Query files in the language's directory take precedence over these.
pub(crate) fn default_queries(name: &str) -> Vec<QueryFileContents> {
    let Some(grammar) = GRAMMARS.iter().find(|grammar| grammar.name == name) else {
        return Vec::new();
    };
    let mut queries = [
        (
            QueryFile::Highlights,
            Cow::Owned(grammar.highlights.join("\n")),
        ),
        (QueryFile::Injections, Cow::Borrowed(grammar.injections)),
    ]
    .into_iter()
    .filter(|(_, query)| !query.is_empty())
    .map(|(query_file, query)| QueryFileContents::new(query_file, query))
    .collect::<Vec<_>>();
    let brackets = [("{", "}"), ("[", "]"), ("(", ")")]
        .into_iter()
        .filter(|(open, close)| {
            [open, close]
                .iter()
                .all(|token| grammar.language.id_for_node_kind(token, false) != 0)
        })
        .map(|(open, close)| format!("(\"{open}\" @open \"{close}\" @close)\n"))
        .collect::<String>();
    if !brackets.is_empty() {
        queries.push(QueryFileContents::new(
            QueryFile::Brackets,
            Cow::Owned(brackets),
        ));
    }
    queries
}

/// Capture names that the queries of the grammar crates use, and the names themes style. An entry
/// also applies to the captures nested under its name.
const THEME_CAPTURE_NAMES: &[(&str, &str)] = &[
    ("character", "string"),
    ("character.special", "string.special"),
    ("comment.documentation", "comment.doc"),
    ("conditional", "keyword"),
    ("constant.builtin.boolean", "boolean"),
    ("constant.character", "string"),
    ("constant.character.escape", "string.escape"),
    ("constant.numeric", "number"),
    ("delimiter", "punctuation.delimiter"),
    ("escape", "string.escape"),
    ("exception", "keyword"),
    ("field", "property"),
    ("float", "number"),
    ("include", "keyword"),
    ("markup.heading", "title"),
    ("markup.link", "link_uri"),
    ("markup.italic", "emphasis"),
    ("markup.bold", "emphasis.strong"),
    ("markup.list", "punctuation.list_marker"),
    ("markup.raw", "text.literal"),
    ("method", "function"),
    ("module", "namespace"),
    ("parameter", "variable.parameter"),
    ("regexp", "string.regex"),
    ("repeat", "keyword"),
    ("storageclass", "keyword"),
    ("string.regexp", "string.regex"),
    ("tag.attribute", "attribute"),
    ("text.uri", "link_uri"),
    ("type.qualifier", "keyword"),
    ("variable.builtin", "variable.special"),
    ("variable.member", "property"),
    ("variable.other.member", "property"),
];

/// Adapts the highlights query of a highlight-only language to how queries are used here:
///
/// - Captures are renamed to the ones themes style.
/// - Later patterns win, but some of the queries expect the first match to win and end with a
///   fallback that matches every identifier, so that fallback moves to the start.
/// - Patterns with predicates that are not evaluated are dropped, as they would always match.
pub(crate) fn normalize_highlights(name: &str, query: &str) -> String {
    let query = rename_captures(query);
    let parsed_query = GRAMMARS
        .iter()
        .find(|grammar| grammar.name == name)
        .and_then(|grammar| tree_sitter::Query::new(&grammar.language, &query).ok());
    // An invalid query is left as is: loading the language reports the error.
    let Some(parsed_query) = parsed_query else {
        return query;
    };
    let (fallbacks, patterns): (Vec<_>, Vec<_>) = (0..parsed_query.pattern_count())
        .filter_map(|index| {
            let start = parsed_query.start_byte_for_pattern(index);
            let end = parsed_query.end_byte_for_pattern(index);
            query.get(start..end)
        })
        .map(str::trim)
        .filter(|pattern| !has_unsupported_predicate(pattern))
        .partition(|pattern| is_identifier_fallback(pattern));
    [fallbacks, patterns].concat().join("\n")
}

fn has_unsupported_predicate(pattern: &str) -> bool {
    let contains_any = |predicates: &[&str]| {
        predicates
            .iter()
            .any(|predicate| pattern.contains(predicate))
    };
    contains_any(&["#lua-match?", "#has-ancestor?"])
        // Without knowing local variables, a pattern is only useful if something else restricts it.
        || (contains_any(&["#is?", "#is-not?"])
            && !contains_any(&["#match?", "#eq?", "#any-of?"]))
}

fn is_identifier_fallback(pattern: &str) -> bool {
    pattern
        .strip_prefix('(')
        .and_then(|pattern| pattern.strip_suffix(") @variable"))
        .is_some_and(|kind| {
            kind.chars()
                .all(|character| character.is_alphanumeric() || character == '_')
        })
}

fn rename_captures(query: &str) -> String {
    let mut renamed = String::with_capacity(query.len());
    let mut rest = query;
    while let Some(start) = rest.find(['"', ';', '@']) {
        let (before, token) = rest.split_at(start);
        renamed.push_str(before);
        let length = match token.as_bytes().first() {
            Some(b'"') => string_length(token),
            Some(b';') => token.find('\n').unwrap_or(token.len()),
            _ => token
                .find(|character: char| {
                    !(character.is_alphanumeric() || matches!(character, '@' | '.' | '_' | '-'))
                })
                .unwrap_or(token.len()),
        };
        let (token, after) = token.split_at(length);
        match token.strip_prefix('@').and_then(theme_capture_name) {
            Some(theme_name) => {
                renamed.push('@');
                renamed.push_str(theme_name);
            }
            None => renamed.push_str(token),
        }
        rest = after;
    }
    renamed.push_str(rest);
    renamed
}

fn theme_capture_name(mut capture: &str) -> Option<&'static str> {
    loop {
        if let Some((_, theme_name)) = THEME_CAPTURE_NAMES
            .iter()
            .find(|(name, _)| *name == capture)
        {
            return Some(theme_name);
        }
        (capture, _) = capture.rsplit_once('.')?;
    }
}

fn string_length(token: &str) -> usize {
    let mut escaped = false;
    for (index, character) in token.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return index + 1,
            _ => {}
        }
    }
    token.len()
}
