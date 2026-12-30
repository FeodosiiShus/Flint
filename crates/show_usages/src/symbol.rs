use std::ops::Range;

use gpui::SharedString;
use language::{BufferSnapshot, CharKind, Node};

const NAME_FIELDS: [&str; 3] = ["name", "pattern", "property"];
const CONSTRUCTOR_NAME: &str = "constructor";
const CONSTRUCTOR_TYPE: &str = "Constructor";
const CONST_KEYWORD: &str = "const";
const BINDING_KEYWORD_FIELD: &str = "kind";
const ASSOCIATED_ITEMS_KIND: &str = "declaration_list";
const ASSOCIATED_ITEM_OWNERS: [&str; 2] = ["impl_item", "trait_item"];
const CONTAINER_NAME_FIELDS: &[(&str, &str)] = &[
    ("class_declaration", "name"),
    ("abstract_class_declaration", "name"),
    ("class", "name"),
    ("interface_declaration", "name"),
    ("type_alias_declaration", "name"),
    ("enum_declaration", "name"),
    ("internal_module", "name"),
    ("module", "name"),
    ("function_declaration", "name"),
    ("generator_function_declaration", "name"),
    ("function_expression", "name"),
    ("generator_function", "name"),
    ("function_signature", "name"),
    ("method_definition", "name"),
    ("method_signature", "name"),
    ("abstract_method_signature", "name"),
    ("struct_item", "name"),
    ("enum_item", "name"),
    ("union_item", "name"),
    ("trait_item", "name"),
    ("mod_item", "name"),
    ("function_item", "name"),
    ("function_signature_item", "name"),
    ("impl_item", "type"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SymbolDescription {
    pub(crate) name: SharedString,
    pub(crate) symbol_type: Option<&'static str>,
    pub(crate) location: Option<SymbolLocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SymbolLocation {
    pub(crate) container: Option<SharedString>,
    pub(crate) path: SharedString,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SymbolTitle {
    pub(crate) emphasized: SharedString,
    pub(crate) location: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeclarationSyntax<'a> {
    pub(crate) kind: &'a str,
    pub(crate) name: &'a str,
    pub(crate) parent_kind: Option<&'a str>,
    pub(crate) grandparent_kind: Option<&'a str>,
    pub(crate) binding_keyword: Option<&'a str>,
}

impl SymbolDescription {
    pub(crate) fn named(name: SharedString) -> Self {
        Self {
            name,
            symbol_type: None,
            location: None,
        }
    }

    pub(crate) fn title(&self) -> SymbolTitle {
        let emphasized = match self.symbol_type {
            Some(symbol_type) => SharedString::from(format!("{symbol_type} {}", self.name)),
            None => self.name.clone(),
        };
        SymbolTitle {
            emphasized,
            location: self.location.as_ref().map(SymbolLocation::text),
        }
    }
}

impl SymbolLocation {
    fn text(&self) -> SharedString {
        let text = match &self.container {
            Some(container) => format!("({container}, {})", self.path),
            None => format!("({})", self.path),
        };
        SharedString::from(text)
    }
}

impl SymbolTitle {
    pub(crate) fn text(&self) -> SharedString {
        match &self.location {
            Some(location) => SharedString::from(format!("{} {location}", self.emphasized)),
            None => self.emphasized.clone(),
        }
    }
}

impl DeclarationSyntax<'_> {
    fn is_associated_item(&self) -> bool {
        self.parent_kind == Some(ASSOCIATED_ITEMS_KIND)
            && self
                .grandparent_kind
                .is_some_and(|kind| ASSOCIATED_ITEM_OWNERS.contains(&kind))
    }
}

pub(crate) fn symbol_type(syntax: &DeclarationSyntax<'_>) -> Option<&'static str> {
    let symbol_type = match syntax.kind {
        "property_signature" => "Property",
        "public_field_definition" | "field_definition" | "field_declaration" => "Field",
        "method_definition" if syntax.name == CONSTRUCTOR_NAME => CONSTRUCTOR_TYPE,
        "method_definition" | "method_signature" | "abstract_method_signature" => "Method",
        "function_declaration" | "generator_function_declaration" => "Function",
        "function_item" | "function_signature_item" if syntax.is_associated_item() => "Method",
        "function_item" | "function_signature_item" => "Function",
        "class_declaration" | "abstract_class_declaration" | "class" => "Class",
        "interface_declaration" => "Interface",
        "type_alias_declaration" | "type_item" => "Type alias",
        "enum_declaration" | "enum_item" => "Enum",
        "enum_body" | "enum_assignment" => "Enum constant",
        "enum_variant" => "Enum variant",
        "variable_declarator" if syntax.binding_keyword == Some(CONST_KEYWORD) => "Constant",
        "variable_declarator" | "let_declaration" => "Variable",
        "required_parameter" | "optional_parameter" | "parameter" => "Parameter",
        "struct_item" => "Struct",
        "trait_item" => "Trait",
        "const_item" => "Constant",
        "static_item" => "Static",
        "mod_item" => "Module",
        "macro_definition" => "Macro",
        _ => return None,
    };
    Some(symbol_type)
}

pub(crate) fn describe_declaration(
    snapshot: &BufferSnapshot,
    name_range: Range<usize>,
    path: SharedString,
) -> SymbolDescription {
    let name_range = single_line_name_range(snapshot, name_range);
    let name = node_text(snapshot, name_range.clone());
    let declaration = declaration_node(snapshot, &name_range);
    let symbol_type =
        declaration.and_then(|declaration| symbol_type(&declaration_syntax(declaration, &name)));
    let scope = declaration.or_else(|| snapshot.syntax_ancestor(name_range));
    let container = scope.and_then(|node| container_name(snapshot, node));
    let name = match (symbol_type, &container) {
        (Some(CONSTRUCTOR_TYPE), Some(class_name)) => class_name.clone(),
        _ => SharedString::from(name),
    };
    SymbolDescription {
        name,
        symbol_type,
        location: Some(SymbolLocation { container, path }),
    }
}

pub(crate) fn describe_symbol_at(
    snapshot: &BufferSnapshot,
    offset: usize,
    path: Option<SharedString>,
) -> SymbolDescription {
    let (word_range, _) = snapshot.surrounding_word(offset, None);
    let name = SharedString::from(node_text(snapshot, word_range.clone()));
    let declared_here = !word_range.is_empty()
        && declaration_node(snapshot, &word_range).is_some_and(|declaration| {
            symbol_type(&declaration_syntax(declaration, &name)).is_some()
        });
    match path {
        Some(path) if declared_here => describe_declaration(snapshot, word_range, path),
        _ => SymbolDescription::named(name),
    }
}

pub(crate) fn has_symbol_at(snapshot: &BufferSnapshot, offset: usize) -> bool {
    let (word_range, kind) = snapshot.surrounding_word(offset, None);
    if word_range.is_empty() || kind != Some(CharKind::Word) {
        return false;
    }
    let Some(layer) = snapshot.smallest_syntax_layer_containing(word_range.clone()) else {
        return true;
    };
    // The smallest node spanning the word: unnamed for keywords, named for
    // a symbol. A symbol's node can be wider than the word the cursor is on
    // (Rust's `r#type` spans the `r#`), so containment is enough.
    let Some(node) = layer
        .node()
        .descendant_for_byte_range(word_range.start, word_range.end)
    else {
        return false;
    };
    node.is_named() && !is_literal_word(&node)
}

fn is_literal_word(node: &Node<'_>) -> bool {
    if matches!(node.kind(), "true" | "false" | "null" | "undefined")
        || is_literal_kind(node.kind())
    {
        return true;
    }
    // Nearest ancestor wins: embedded code inside a literal (`` `${value}` ``,
    // an f-string's `{value}`) has a substitution/interpolation ancestor
    // below the literal one, so the walk stops there instead of reaching it.
    for ancestor in ancestors(node) {
        let kind = ancestor.kind();
        if kind.contains("substitution")
            || kind.contains("interpolation")
            || kind.contains("template_type")
        {
            return false;
        }
        if is_literal_kind(kind) {
            return true;
        }
    }
    false
}

fn ancestors<'a>(node: &Node<'a>) -> impl Iterator<Item = Node<'a>> {
    std::iter::successors(node.parent(), |parent| parent.parent())
}

fn is_literal_kind(kind: &str) -> bool {
    kind.contains("string")
        || kind.contains("number")
        || kind.contains("boolean")
        || kind.contains("char")
        || kind.contains("regex")
        || kind.contains("integer")
        || kind.contains("float")
        || kind == "comment"
        || kind.ends_with("_comment")
}

fn single_line_name_range(snapshot: &BufferSnapshot, name_range: Range<usize>) -> Range<usize> {
    let spans_lines = snapshot
        .text_for_range(name_range.clone())
        .any(|chunk| chunk.contains('\n'));
    if name_range.is_empty() || spans_lines {
        snapshot.surrounding_word(name_range.start, None).0
    } else {
        name_range
    }
}

fn declaration_node<'a>(
    snapshot: &'a BufferSnapshot,
    name_range: &Range<usize>,
) -> Option<Node<'a>> {
    let enclosing = snapshot.syntax_ancestor(name_range.clone())?;
    let mut node = enclosing.named_descendant_for_byte_range(name_range.start, name_range.end)?;
    loop {
        if declares_name(node, name_range) {
            return Some(node);
        }
        if node.id() == enclosing.id() {
            return None;
        }
        node = node.parent()?;
    }
}

fn declares_name(node: Node<'_>, name_range: &Range<usize>) -> bool {
    let mut cursor = node.walk();
    NAME_FIELDS.into_iter().any(|field| {
        node.children_by_field_name(field, &mut cursor)
            .any(|child| child.byte_range() == *name_range)
    })
}

fn declaration_syntax<'a>(declaration: Node<'a>, name: &'a str) -> DeclarationSyntax<'a> {
    let parent = declaration.parent();
    DeclarationSyntax {
        kind: declaration.kind(),
        name,
        parent_kind: parent.map(|parent| parent.kind()),
        grandparent_kind: parent
            .and_then(|parent| parent.parent())
            .map(|grandparent| grandparent.kind()),
        binding_keyword: parent
            .and_then(|parent| parent.child_by_field_name(BINDING_KEYWORD_FIELD))
            .map(|keyword| keyword.kind()),
    }
}

fn container_name(snapshot: &BufferSnapshot, node: Node<'_>) -> Option<SharedString> {
    let mut ancestor = node.parent();
    while let Some(current) = ancestor {
        let name = CONTAINER_NAME_FIELDS
            .iter()
            .find(|(kind, _)| *kind == current.kind())
            .and_then(|(_, field)| current.child_by_field_name(field))
            .map(|name_node| node_text(snapshot, name_node.byte_range()))
            .filter(|name| !name.is_empty());
        if let Some(name) = name {
            return Some(SharedString::from(name));
        }
        ancestor = current.parent();
    }
    None
}

fn node_text(snapshot: &BufferSnapshot, range: Range<usize>) -> String {
    let text = snapshot.text_for_range(range).collect::<String>();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor::test::editor_lsp_test_context::EditorLspTestContext;
    use gpui::{AppContext as _, TestAppContext};
    use language::{
        Buffer, BufferSnapshot, Language, LanguageConfig, rust_lang, tree_sitter_python,
    };
    use pretty_assertions::assert_eq;

    fn syntax<'a>(kind: &'a str, name: &'a str) -> DeclarationSyntax<'a> {
        DeclarationSyntax {
            kind,
            name,
            parent_kind: None,
            grandparent_kind: None,
            binding_keyword: None,
        }
    }

    fn located(
        name: &str,
        symbol_type: Option<&'static str>,
        container: Option<&str>,
        path: &str,
    ) -> SymbolDescription {
        SymbolDescription {
            name: SharedString::from(name.to_string()),
            symbol_type,
            location: Some(SymbolLocation {
                container: container.map(|container| SharedString::from(container.to_string())),
                path: SharedString::from(path.to_string()),
            }),
        }
    }

    #[test]
    fn typescript_declarations_map_to_intellij_type_names() {
        assert_eq!(
            symbol_type(&syntax("property_signature", "qaseCode")),
            Some("Property")
        );
        assert_eq!(
            symbol_type(&syntax("public_field_definition", "limit")),
            Some("Field")
        );
        assert_eq!(
            symbol_type(&syntax("method_definition", "constructor")),
            Some("Constructor")
        );
        assert_eq!(
            symbol_type(&syntax("method_definition", "send")),
            Some("Method")
        );
        assert_eq!(
            symbol_type(&syntax("method_signature", "send")),
            Some("Method")
        );
        assert_eq!(
            symbol_type(&syntax("abstract_method_signature", "send")),
            Some("Method")
        );
        assert_eq!(
            symbol_type(&syntax("function_declaration", "report")),
            Some("Function")
        );
        assert_eq!(
            symbol_type(&syntax("abstract_class_declaration", "Reporter")),
            Some("Class")
        );
        assert_eq!(
            symbol_type(&syntax("interface_declaration", "QaseReporterOptions")),
            Some("Interface")
        );
        assert_eq!(
            symbol_type(&syntax("type_alias_declaration", "Code")),
            Some("Type alias")
        );
        assert_eq!(
            symbol_type(&syntax("enum_declaration", "Status")),
            Some("Enum")
        );
        assert_eq!(
            symbol_type(&syntax("enum_body", "Passed")),
            Some("Enum constant")
        );
        assert_eq!(
            symbol_type(&syntax("enum_assignment", "Failed")),
            Some("Enum constant")
        );
        assert_eq!(
            symbol_type(&syntax("optional_parameter", "code")),
            Some("Parameter")
        );
    }

    #[test]
    fn variable_declarators_are_constants_only_under_const() {
        let constant = DeclarationSyntax {
            binding_keyword: Some("const"),
            ..syntax("variable_declarator", "LIMIT")
        };
        let variable = DeclarationSyntax {
            binding_keyword: Some("let"),
            ..syntax("variable_declarator", "counter")
        };

        assert_eq!(symbol_type(&constant), Some("Constant"));
        assert_eq!(symbol_type(&variable), Some("Variable"));
        assert_eq!(
            symbol_type(&syntax("variable_declarator", "legacy")),
            Some("Variable")
        );
    }

    #[test]
    fn rust_functions_are_methods_only_inside_impl_or_trait() {
        let associated = |owner| DeclarationSyntax {
            parent_kind: Some("declaration_list"),
            grandparent_kind: Some(owner),
            ..syntax("function_item", "new")
        };

        assert_eq!(symbol_type(&associated("impl_item")), Some("Method"));
        assert_eq!(symbol_type(&associated("trait_item")), Some("Method"));
        assert_eq!(symbol_type(&associated("mod_item")), Some("Function"));
        assert_eq!(
            symbol_type(&syntax("function_item", "main")),
            Some("Function")
        );
        assert_eq!(symbol_type(&syntax("struct_item", "Point")), Some("Struct"));
        assert_eq!(
            symbol_type(&syntax("enum_variant", "Red")),
            Some("Enum variant")
        );
        assert_eq!(
            symbol_type(&syntax("field_declaration", "x")),
            Some("Field")
        );
        assert_eq!(symbol_type(&syntax("static_item", "NAME")), Some("Static"));
        assert_eq!(symbol_type(&syntax("mod_item", "inner")), Some("Module"));
        assert_eq!(
            symbol_type(&syntax("macro_definition", "noop")),
            Some("Macro")
        );
    }

    #[test]
    fn unknown_syntax_has_no_type() {
        assert_eq!(symbol_type(&syntax("call_expression", "helper")), None);
        assert_eq!(symbol_type(&syntax("member_expression", "qaseCode")), None);
    }

    #[test]
    fn title_shows_type_and_name_then_container_and_path() {
        let title = located(
            "qaseCode",
            Some("Property"),
            Some("QaseReporterOptions"),
            "automation/reporters/qase-reporter.ts",
        )
        .title();

        assert_eq!(title.emphasized, "Property qaseCode");
        assert_eq!(
            title.location.as_deref(),
            Some("(QaseReporterOptions, automation/reporters/qase-reporter.ts)")
        );
        assert_eq!(
            title.text(),
            "Property qaseCode (QaseReporterOptions, automation/reporters/qase-reporter.ts)"
        );
    }

    #[test]
    fn title_without_container_shows_only_the_path() {
        let title = located("report", Some("Function"), None, "src/report.ts").title();

        assert_eq!(title.text(), "Function report (src/report.ts)");
    }

    #[test]
    fn title_of_unknown_kind_shows_the_bare_name_with_its_location() {
        let title = located("qaseCode", None, Some("config"), "src/config.ts").title();

        assert_eq!(title.emphasized, "qaseCode");
        assert_eq!(title.text(), "qaseCode (config, src/config.ts)");
    }

    fn offset_in(text: &str, needle: &str, char_index: usize) -> usize {
        let start = text.find(needle).expect("needle is in the sample text");
        match needle.char_indices().nth(char_index) {
            Some((byte_index, _)) => start + byte_index,
            None => start + needle.len(),
        }
    }

    fn assert_symbol_cases(
        language: &str,
        snapshot: &BufferSnapshot,
        cases: &[(&str, usize, bool)],
    ) {
        for (place, offset, expected) in cases {
            assert_eq!(
                has_symbol_at(snapshot, *offset),
                *expected,
                "{language}: {place}"
            );
        }
    }

    // The empty-line and keyword cases already returned false once the file
    // was parsed (empty-word guard; a keyword's smallest node is unnamed),
    // so here they are a regression guard. The cases that were wrong before
    // this fix are the literals: a word in a string or comment, `true` and
    // numbers have a named smallest node. With no syntax layer yet,
    // has_symbol_at still answers true, because LanguageScope has word
    // characters but no keyword list, so an unparsed word may be a symbol.
    #[gpui::test]
    async fn has_symbol_at_is_true_only_on_a_symbol(cx: &mut TestAppContext) {
        assert_typescript_symbols(cx).await;
        assert_rust_and_python_symbols(cx);
    }

    async fn assert_typescript_symbols(cx: &mut TestAppContext) {
        let mut typescript =
            EditorLspTestContext::new_typescript(lsp::ServerCapabilities::default(), cx).await;
        let typescript_text = "function run() {\n    const value = 1;\n    const café = 2;\n    const змінна = 3;\n\n    if (value) { return café + змінна; }\n}\nclass A { m() { return this.x; } }\nclass B extends A { m() { return super.m(); } }\nconst text = \"hello world\";\nconst quoted = \"single\";\nconst flag = true;\nconst count = 42;\nconst greeting = `hello ${value} world`;\nconst nested = `x${\"inner\"}y`;\ntype Greeting = `hi${Foo}`;\n// commentword here\n";
        typescript.set_state(&format!("ˇ{typescript_text}"));
        typescript.run_until_parked();
        let typescript_snapshot = typescript.buffer_snapshot();
        let typescript_cases = [
            ("identifier", offset_in(typescript_text, "value", 1), true),
            ("function name", offset_in(typescript_text, "run", 1), true),
            (
                "identifier starting with a multi-byte character",
                offset_in(typescript_text, "змінна", 0),
                true,
            ),
            (
                "identifier with a multi-byte character inside",
                offset_in(typescript_text, "café", 3),
                true,
            ),
            ("this", offset_in(typescript_text, "this", 1), true),
            ("super", offset_in(typescript_text, "super", 1), true),
            (
                "empty line",
                offset_in(typescript_text, "\n\n    if", 1),
                false,
            ),
            ("keyword if", offset_in(typescript_text, "if", 1), false),
            (
                "keyword return",
                offset_in(typescript_text, "return", 1),
                false,
            ),
            (
                "keyword function",
                offset_in(typescript_text, "function", 1),
                false,
            ),
            (
                "keyword const",
                offset_in(typescript_text, "const", 1),
                false,
            ),
            (
                "word in a longer string",
                offset_in(typescript_text, "hello", 1),
                false,
            ),
            (
                "word in a single-word string",
                offset_in(typescript_text, "single", 1),
                false,
            ),
            ("true", offset_in(typescript_text, "true", 1), false),
            ("number", offset_in(typescript_text, "42", 0), false),
            (
                "identifier in a template substitution",
                offset_in(typescript_text, "${value}", 3),
                true,
            ),
            (
                "word in a template's plain text",
                offset_in(typescript_text, "`hello", 2),
                false,
            ),
            (
                "word in a string inside a template substitution",
                offset_in(typescript_text, "inner", 1),
                false,
            ),
            (
                "identifier in a template type",
                offset_in(typescript_text, "${Foo}", 3),
                true,
            ),
            (
                "word in a comment",
                offset_in(typescript_text, "commentword", 1),
                false,
            ),
        ];
        assert_symbol_cases("TypeScript", &typescript_snapshot, &typescript_cases);
    }

    fn assert_rust_and_python_symbols(cx: &mut TestAppContext) {
        let rust_text = "struct S;\nimpl S {\n    fn m(&self) {\n        let café = 1;\n        let змінна = 2;\n        let mut value = 3;\n        let r#type = 4;\n        let quoted = \"single\";\n        let count = 42;\n\n        if true { println!(\"{}\", café + змінна + value); }\n        crate::foo();\n        super::bar();\n        let _ = self;\n    }\n}\n";
        let rust_buffer = cx.new(|cx| Buffer::local(rust_text, cx).with_language(rust_lang(), cx));
        let rust_snapshot = rust_buffer.update(cx, |buffer, _| buffer.snapshot());
        let rust_cases = [
            ("identifier", offset_in(rust_text, "value", 1), true),
            (
                "identifier starting with a multi-byte character",
                offset_in(rust_text, "змінна", 0),
                true,
            ),
            (
                "identifier with a multi-byte character inside",
                offset_in(rust_text, "café", 3),
                true,
            ),
            ("raw identifier", offset_in(rust_text, "r#type", 3), true),
            ("self", offset_in(rust_text, "self", 1), true),
            ("super", offset_in(rust_text, "super", 1), true),
            (
                "empty line",
                offset_in(rust_text, "\n\n        if", 1),
                false,
            ),
            ("keyword if", offset_in(rust_text, "if", 1), false),
            ("true", offset_in(rust_text, "true", 1), false),
            (
                "word in a single-word string",
                offset_in(rust_text, "single", 1),
                false,
            ),
            ("number", offset_in(rust_text, "42", 0), false),
        ];
        assert_symbol_cases("Rust", &rust_snapshot, &rust_cases);

        let python_text = "value = 1\ntext = f\"hello {value} world\"\nplain = \"single\"\n";
        let python = std::sync::Arc::new(Language::new(
            LanguageConfig {
                name: "Python".into(),
                ..Default::default()
            },
            Some(tree_sitter_python::LANGUAGE.into()),
        ));
        let python_buffer = cx.new(|cx| Buffer::local(python_text, cx).with_language(python, cx));
        cx.run_until_parked();
        let python_snapshot = python_buffer.update(cx, |buffer, _| buffer.snapshot());
        let python_cases = [
            ("identifier", offset_in(python_text, "value = 1", 1), true),
            (
                "identifier in an f-string interpolation",
                offset_in(python_text, "{value}", 2),
                true,
            ),
            (
                "word in an f-string's plain text",
                offset_in(python_text, "hello", 1),
                false,
            ),
            (
                "word in a plain string",
                offset_in(python_text, "single", 1),
                false,
            ),
        ];
        assert_symbol_cases("Python", &python_snapshot, &python_cases);
    }

    #[test]
    fn title_of_an_unresolved_symbol_is_its_name() {
        let title = SymbolDescription::named(SharedString::from("helper")).title();

        assert_eq!(title.location, None);
        assert_eq!(title.text(), "helper");
    }
}
