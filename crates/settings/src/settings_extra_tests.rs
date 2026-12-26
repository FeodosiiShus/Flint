#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 3923 lines")
)]
use std::sync::Arc;

use collections::{HashMap, IndexMap};
use ec4rs::property::{
    EndOfLine, FinalNewline, IndentSize, IndentStyle, MaxLineLen, TabWidth, TrimTrailingWs,
};
use gpui::{App, DummyKeyboardMapper, KeybindingKeystroke, Keystroke};
use serde_json::{Value, json};
use settings_content::{
    BaseKeymapContent, FontFamilyName, FontFeaturesContent, FontSize, FontStyleContent,
    FontWeightContent, ModifiersContent, PixelSetting, WindowBackgroundContent,
};
use util::{asset_str, rel_path::RelPath};

use crate::{
    BaseKeymap, Editorconfig, EditorconfigStore, IntoGpui, KeybindSource, KeybindUpdateOperation,
    KeybindUpdateTarget, KeymapFile, KeymapFileLoadResult, LocalSettingsPath, MigrationStatus,
    ParseStatus, Settings, SettingsAssets, SettingsContent, SettingsStore, VsCodeSettings,
    VsCodeSettingsSource, WorktreeId, default_keymap, default_semantic_token_rules,
    default_settings, initial_keymap_content, initial_project_settings_content,
    initial_user_settings_content, parse_json_with_comments, test_settings, visual_test_settings,
};

gpui::actions!(settings_extra_tests, [SimpleAction, OtherAction]);

macro_rules! display_test {
    ($name:ident, $value:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($value.to_string(), $expected);
        }
    };
}

macro_rules! keymap_content_roundtrip_test {
    ($name:ident, $content:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let keymap = BaseKeymap::from($content);
            assert_eq!(keymap, $expected);
            let content: BaseKeymapContent = keymap.into();
            assert_eq!(content, $content);
        }
    };
}

macro_rules! serde_roundtrip_test {
    ($name:ident, $value:expr, $json:expr) => {
        #[test]
        fn $name() {
            let serialized = serde_json::to_string(&$value).expect("serializes");
            assert_eq!(serialized, $json);
            let parsed: BaseKeymap = serde_json::from_str(&serialized).expect("deserializes");
            assert_eq!(parsed, $value);
        }
    };
}

display_test!(base_keymap_display_zed, BaseKeymap::Zed, "Zed");
display_test!(base_keymap_display_vscode, BaseKeymap::VSCode, "VS Code");
display_test!(
    base_keymap_display_jetbrains,
    BaseKeymap::JetBrains,
    "JetBrains"
);
display_test!(
    base_keymap_display_sublime_text,
    BaseKeymap::SublimeText,
    "Sublime Text"
);
display_test!(base_keymap_display_atom, BaseKeymap::Atom, "Atom");
display_test!(
    base_keymap_display_textmate,
    BaseKeymap::TextMate,
    "TextMate"
);
display_test!(base_keymap_display_emacs, BaseKeymap::Emacs, "Emacs (beta)");
display_test!(
    base_keymap_display_cursor,
    BaseKeymap::Cursor,
    "Cursor (beta)"
);
display_test!(base_keymap_display_none, BaseKeymap::None, "None");

keymap_content_roundtrip_test!(
    base_keymap_from_content_zed,
    BaseKeymapContent::Zed,
    BaseKeymap::Zed
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_vscode,
    BaseKeymapContent::VSCode,
    BaseKeymap::VSCode
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_jetbrains,
    BaseKeymapContent::JetBrains,
    BaseKeymap::JetBrains
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_sublime,
    BaseKeymapContent::SublimeText,
    BaseKeymap::SublimeText
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_atom,
    BaseKeymapContent::Atom,
    BaseKeymap::Atom
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_textmate,
    BaseKeymapContent::TextMate,
    BaseKeymap::TextMate
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_emacs,
    BaseKeymapContent::Emacs,
    BaseKeymap::Emacs
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_cursor,
    BaseKeymapContent::Cursor,
    BaseKeymap::Cursor
);
keymap_content_roundtrip_test!(
    base_keymap_from_content_none,
    BaseKeymapContent::None,
    BaseKeymap::None
);

serde_roundtrip_test!(base_keymap_serde_zed, BaseKeymap::Zed, "\"Zed\"");
serde_roundtrip_test!(base_keymap_serde_vscode, BaseKeymap::VSCode, "\"VSCode\"");
serde_roundtrip_test!(
    base_keymap_serde_jetbrains,
    BaseKeymap::JetBrains,
    "\"JetBrains\""
);
serde_roundtrip_test!(
    base_keymap_serde_sublime,
    BaseKeymap::SublimeText,
    "\"SublimeText\""
);
serde_roundtrip_test!(base_keymap_serde_atom, BaseKeymap::Atom, "\"Atom\"");
serde_roundtrip_test!(
    base_keymap_serde_textmate,
    BaseKeymap::TextMate,
    "\"TextMate\""
);
serde_roundtrip_test!(base_keymap_serde_emacs, BaseKeymap::Emacs, "\"Emacs\"");
serde_roundtrip_test!(base_keymap_serde_cursor, BaseKeymap::Cursor, "\"Cursor\"");
serde_roundtrip_test!(base_keymap_serde_none, BaseKeymap::None, "\"None\"");

#[cfg(target_os = "macos")]
mod macos_asset_paths {
    use super::*;

    #[test]
    fn base_keymap_asset_path_zed() {
        assert_eq!(BaseKeymap::Zed.asset_path(), None);
    }

    #[test]
    fn base_keymap_asset_path_vscode() {
        assert_eq!(
            BaseKeymap::VSCode.asset_path(),
            Some("keymaps/macos/vscode.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_jetbrains() {
        assert_eq!(
            BaseKeymap::JetBrains.asset_path(),
            Some("keymaps/macos/jetbrains.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_sublime() {
        assert_eq!(
            BaseKeymap::SublimeText.asset_path(),
            Some("keymaps/macos/sublime_text.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_atom() {
        assert_eq!(
            BaseKeymap::Atom.asset_path(),
            Some("keymaps/macos/atom.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_textmate() {
        assert_eq!(
            BaseKeymap::TextMate.asset_path(),
            Some("keymaps/macos/textmate.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_emacs() {
        assert_eq!(
            BaseKeymap::Emacs.asset_path(),
            Some("keymaps/macos/emacs.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_cursor() {
        assert_eq!(
            BaseKeymap::Cursor.asset_path(),
            Some("keymaps/macos/cursor.json")
        );
    }

    #[test]
    fn base_keymap_asset_path_none() {
        assert_eq!(BaseKeymap::None.asset_path(), None);
    }
}

#[cfg(not(target_os = "macos"))]
mod other_asset_paths {
    use super::*;

    #[test]
    fn base_keymap_asset_path_none_everywhere() {
        for keymap in [
            BaseKeymap::Zed,
            BaseKeymap::VSCode,
            BaseKeymap::JetBrains,
            BaseKeymap::SublimeText,
            BaseKeymap::Atom,
            BaseKeymap::TextMate,
            BaseKeymap::Emacs,
            BaseKeymap::Cursor,
            BaseKeymap::None,
        ] {
            assert_eq!(keymap.asset_path(), None);
        }
    }
}

macro_rules! option_lookup_test {
    ($name:ident, $option:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert!(BaseKeymap::names().any(|name| name == $option));
            assert_eq!(BaseKeymap::from_names($option), $expected);
        }
    };
}

option_lookup_test!(base_keymap_lookup_default, "Zed (Default)", BaseKeymap::Zed);
option_lookup_test!(base_keymap_lookup_vscode, "VS Code", BaseKeymap::VSCode);
option_lookup_test!(base_keymap_lookup_atom, "Atom", BaseKeymap::Atom);
option_lookup_test!(
    base_keymap_lookup_jetbrains,
    "JetBrains",
    BaseKeymap::JetBrains
);
option_lookup_test!(
    base_keymap_lookup_sublime,
    "Sublime Text",
    BaseKeymap::SublimeText
);
option_lookup_test!(base_keymap_lookup_emacs, "Emacs (beta)", BaseKeymap::Emacs);

#[cfg(target_os = "macos")]
option_lookup_test!(
    base_keymap_lookup_textmate,
    "TextMate",
    BaseKeymap::TextMate
);

option_lookup_test!(base_keymap_lookup_cursor, "Cursor", BaseKeymap::Cursor);

#[test]
fn base_keymap_unknown_option_falls_back_to_default() {
    assert_eq!(BaseKeymap::from_names("Not A Keymap"), BaseKeymap::Zed);
}

#[test]
fn base_keymap_empty_option_falls_back_to_default() {
    assert_eq!(BaseKeymap::from_names(""), BaseKeymap::Zed);
}

#[test]
fn base_keymap_names_match_options() {
    let names: Vec<_> = BaseKeymap::names().collect();
    assert_eq!(names.len(), BaseKeymap::OPTIONS.len());
    for (name, _) in BaseKeymap::OPTIONS {
        assert!(names.contains(&name));
    }
}

#[test]
fn base_keymap_setting_reads_content() {
    let content: SettingsContent =
        serde_json::from_str(r#"{"base_keymap": "JetBrains"}"#).expect("valid settings");
    assert_eq!(BaseKeymap::from_settings(&content), BaseKeymap::JetBrains);
}

#[test]
fn keymap_file_parse_empty_input_has_no_sections() {
    let parsed = KeymapFile::parse("").expect("empty keymap parses");
    assert_eq!(parsed.sections().count(), 0);
}

#[test]
fn keymap_file_parse_whitespace_input_has_no_sections() {
    let parsed = KeymapFile::parse("  \n\t  ").expect("whitespace keymap parses");
    assert_eq!(parsed.sections().count(), 0);
}

#[test]
fn keymap_file_parse_empty_array_has_no_sections() {
    let parsed = KeymapFile::parse("[]").expect("empty array parses");
    assert_eq!(parsed.sections().count(), 0);
}

#[test]
fn keymap_file_parse_array_with_comments_and_trailing_comma() {
    let parsed = KeymapFile::parse(
        r#"[
            {
                "context": "Editor",
                "bindings": {
                    "ctrl-a": "editor::SelectAll",
                },
            },
        ]"#,
    )
    .expect("comments and trailing commas parse");
    assert_eq!(parsed.sections().count(), 1);
    let section = parsed.sections().next().expect("section");
    assert_eq!(section.context, "Editor");
    assert_eq!(section.bindings().count(), 1);
}

#[test]
fn keymap_file_parse_multiple_sections_preserves_order() {
    let parsed = KeymapFile::parse(
        r#"[
            {"context": "First", "bindings": {"a": "one::Action"}},
            {"context": "Second", "bindings": {"b": "two::Action"}},
            {"context": "Third", "bindings": {"c": "three::Action"}}
        ]"#,
    )
    .expect("multiple sections parse");
    let contexts: Vec<_> = parsed
        .sections()
        .map(|section| section.context.as_str())
        .collect();
    assert_eq!(contexts, vec!["First", "Second", "Third"]);
}

#[test]
fn keymap_file_parse_section_without_bindings_has_no_entries() {
    let parsed = KeymapFile::parse(r#"[{"context": "Editor"}]"#).expect("section parses");
    let section = parsed.sections().next().expect("section");
    assert_eq!(section.bindings().count(), 0);
    assert_eq!(section.context, "Editor");
}

#[test]
fn keymap_file_parse_preserves_action_value_null() {
    let parsed = KeymapFile::parse(r#"[{"bindings": {"a": null}}]"#).expect("null action parses");
    let (_, action) = parsed
        .sections()
        .next()
        .expect("section")
        .bindings()
        .next()
        .expect("binding");
    assert_eq!(
        KeymapFile::parse_action(action).expect("action parses"),
        None
    );
}

#[test]
fn keymap_file_parse_preserves_action_value_string() {
    let parsed = KeymapFile::parse(r#"[{"bindings": {"a": "editor::Save"}}]"#)
        .expect("string action parses");
    let (_, action) = parsed
        .sections()
        .next()
        .expect("section")
        .bindings()
        .next()
        .expect("binding");
    let (name, input) = KeymapFile::parse_action(action)
        .expect("action parses")
        .expect("named action");
    assert_eq!(name, "editor::Save");
    assert_eq!(input, None);
}

#[test]
fn keymap_file_parse_preserves_action_array_input() {
    let parsed = KeymapFile::parse(r#"[{"bindings": {"a": ["editor::Move", {"line": 4}]}}]"#)
        .expect("array action parses");
    let (_, action) = parsed
        .sections()
        .next()
        .expect("section")
        .bindings()
        .next()
        .expect("binding");
    let (name, input) = KeymapFile::parse_action(action)
        .expect("action parses")
        .expect("named action");
    assert_eq!(name, "editor::Move");
    assert_eq!(input, Some(&json!({"line": 4})));
}

#[test]
fn keymap_file_parse_rejects_malformed_json() {
    assert!(KeymapFile::parse("[{").is_err());
}

#[test]
fn keymap_file_parse_rejects_object_root() {
    assert!(KeymapFile::parse(r#"{"bindings": {}}"#).is_err());
}

#[test]
fn keymap_file_parse_rejects_string_root() {
    assert!(KeymapFile::parse(r#""bindings""#).is_err());
}

#[test]
fn keymap_file_parse_rejects_binding_map_as_section() {
    assert!(KeymapFile::parse(r#"[["a", "b"]]"#).is_err());
}

macro_rules! parse_action_case {
    ($name:ident, $value:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let keymap = KeymapFile::parse(&format!(r#"[{{"bindings": {{"k": {}}}}}]"#, $value))
                .expect("keymap parses");
            let (_, action) = keymap
                .sections()
                .next()
                .expect("section")
                .bindings()
                .next()
                .expect("binding");
            let parsed = KeymapFile::parse_action(action)
                .expect("action parses")
                .map(|(name, input)| (name.clone(), input.cloned()));
            let expected = $expected
                .map(|(name, input): (&str, Option<&Value>)| (name.to_string(), input.cloned()));
            assert_eq!(parsed, expected);
        }
    };
}

parse_action_case!(parse_action_empty_string_name, r#""""#, Some(("", None)));
parse_action_case!(
    parse_action_plain_name,
    "\"workspace::Open\"",
    Some(("workspace::Open", None))
);
parse_action_case!(
    parse_action_array_with_null_input,
    r#"["workspace::Open", null]"#,
    Some(("workspace::Open", Some(&Value::Null)))
);
parse_action_case!(
    parse_action_array_with_bool_input,
    r#"["workspace::Open", true]"#,
    Some(("workspace::Open", Some(&Value::Bool(true))))
);
parse_action_case!(
    parse_action_array_with_number_input,
    r#"["editor::Move", 7]"#,
    Some(("editor::Move", Some(&json!(7))))
);
parse_action_case!(
    parse_action_array_with_string_input,
    r#"["editor::Move", "left"]"#,
    Some(("editor::Move", Some(&json!("left"))))
);
parse_action_case!(
    parse_action_array_with_array_input,
    r#"["editor::Move", [1, 2]]"#,
    Some(("editor::Move", Some(&json!([1, 2]))))
);
parse_action_case!(
    parse_action_array_with_object_input,
    r#"["editor::Move", {"column": 2}]"#,
    Some(("editor::Move", Some(&json!({"column": 2}))))
);

macro_rules! parse_action_error_case {
    ($name:ident, $value:expr, $needle:expr) => {
        #[test]
        fn $name() {
            let keymap = KeymapFile::parse(&format!(r#"[{{"bindings": {{"k": {}}}}}]"#, $value))
                .expect("keymap parses");
            let (_, action) = keymap
                .sections()
                .next()
                .expect("section")
                .bindings()
                .next()
                .expect("binding");
            let error = KeymapFile::parse_action(action).expect_err("action is invalid");
            assert!(
                error.contains($needle),
                "error {error:?} should contain {:?}",
                $needle
            );
        }
    };
}

parse_action_error_case!(
    parse_action_array_zero_items_is_error,
    "[]",
    "expected two-element array"
);
parse_action_error_case!(
    parse_action_array_one_item_is_error,
    r#"["workspace::Open"]"#,
    "expected two-element array"
);
parse_action_error_case!(
    parse_action_array_three_items_is_error,
    r#"["workspace::Open", 1, 2]"#,
    "expected two-element array"
);
parse_action_error_case!(
    parse_action_array_non_string_name_is_error,
    r#"[1, "input"]"#,
    "first element is not a string"
);
parse_action_error_case!(
    parse_action_number_value_is_error,
    "42",
    "expected two-element array"
);
parse_action_error_case!(
    parse_action_bool_value_is_error,
    "false",
    "expected two-element array"
);
parse_action_error_case!(
    parse_action_object_value_is_error,
    r#"{"name": "workspace::Open"}"#,
    "expected two-element array"
);

macro_rules! load_error_case {
    ($name:ident, $keymap:expr, $needle:expr) => {
        #[gpui::test]
        fn $name(cx: &mut App) {
            match KeymapFile::load($keymap, cx) {
                KeymapFileLoadResult::SomeFailedToLoad { error_message, .. } => {
                    assert!(
                        error_message.0.contains($needle),
                        "message {:?} should contain {:?}",
                        error_message.0,
                        $needle
                    );
                }
                KeymapFileLoadResult::JsonParseFailure { error } => {
                    panic!("expected partial load failure, got JSON error: {error}");
                }
                KeymapFileLoadResult::Success { .. } => {
                    panic!("expected partial load failure, got success");
                }
            }
        }
    };
}

load_error_case!(
    keymap_load_invalid_context_reports_context_error,
    r#"[{"context": "Editor &&", "bindings": {"a": "settings_extra_tests::SimpleAction"}}]"#,
    "Parse error in section `context` field"
);
load_error_case!(
    keymap_load_unknown_action_reports_missing_action,
    r#"[{"bindings": {"a": "settings_extra_tests::Missing"}}]"#,
    "didn't find an action named"
);
load_error_case!(
    keymap_load_invalid_keystroke_reports_keystroke,
    r#"[{"bindings": {"ctrl-a-b": "settings_extra_tests::SimpleAction"}}]"#,
    "invalid keystroke"
);
load_error_case!(
    keymap_load_unrecognized_field_is_reported,
    r#"[{"bindings": {"a": "settings_extra_tests::SimpleAction"}, "mystery": 1}]"#,
    "Unrecognized fields"
);
load_error_case!(
    keymap_load_bad_action_array_reports_shape,
    r#"[{"bindings": {"a": ["settings_extra_tests::SimpleAction"]}}]"#,
    "expected two-element array"
);
load_error_case!(
    keymap_load_unbind_null_reports_target_error,
    r#"[{"unbind": {"a": null}}]"#,
    "expected action name string or [name, input] array."
);
load_error_case!(
    keymap_load_unbind_unbind_reports_target_error,
    r#"[{"unbind": {"a": ["zed::Unbind", "settings_extra_tests::SimpleAction"]}}]"#,
    "as an unbind target"
);
#[gpui::test]
fn keymap_load_scalar_root_reports_json_parse_failure(cx: &mut App) {
    assert!(matches!(
        KeymapFile::load("42", cx),
        KeymapFileLoadResult::JsonParseFailure { .. }
    ));
}

#[gpui::test]
fn keymap_load_success_reports_bindings(cx: &mut App) {
    let result = KeymapFile::load(
        r#"[{"context": "Editor", "bindings": {"ctrl-s": "settings_extra_tests::SimpleAction"}}]"#,
        cx,
    );
    match result {
        KeymapFileLoadResult::Success { key_bindings } => {
            assert_eq!(key_bindings.len(), 1);
            assert_eq!(
                key_bindings[0].action().name(),
                "settings_extra_tests::SimpleAction"
            );
        }
        other => panic!("expected success, got {other:?}"),
    }
}

#[gpui::test]
fn keymap_load_partial_failure_keeps_valid_bindings(cx: &mut App) {
    let result = KeymapFile::load(
        r#"[{"bindings": {"ctrl-s": "settings_extra_tests::SimpleAction", "bad-key": "settings_extra_tests::Missing"}}]"#,
        cx,
    );
    match result {
        KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
            assert_eq!(key_bindings.len(), 1);
            assert_eq!(
                key_bindings[0].action().name(),
                "settings_extra_tests::SimpleAction"
            );
        }
        other => panic!("expected partial failure, got {other:?}"),
    }
}

#[gpui::test]
fn keymap_load_json_failure_returns_json_parse_failure(cx: &mut App) {
    let result = KeymapFile::load("[{", cx);
    assert!(matches!(
        result,
        KeymapFileLoadResult::JsonParseFailure { .. }
    ));
}

fn parse_keystrokes(keystrokes: &str) -> Vec<KeybindingKeystroke> {
    keystrokes
        .split_whitespace()
        .map(|source| {
            KeybindingKeystroke::new_with_mapper(
                Keystroke::parse(source).expect("valid test keystroke"),
                false,
                &DummyKeyboardMapper,
            )
        })
        .collect()
}

fn canonical_keystrokes(keystrokes: &str) -> String {
    parse_keystrokes(keystrokes)
        .iter()
        .map(|keystroke| keystroke.inner().unparse())
        .collect::<Vec<_>>()
        .join(" ")
}

fn update_keymap_value(
    input: &str,
    operation: KeybindUpdateOperation,
    deprecated_aliases: &[(&'static str, &'static str)],
) -> Value {
    let aliases: HashMap<&'static str, &'static str> = deprecated_aliases.iter().copied().collect();
    let output = KeymapFile::update_keybinding(
        operation,
        input.to_string(),
        4,
        &DummyKeyboardMapper,
        &aliases,
    )
    .expect("keymap update succeeds");
    serde_json::from_str(&output).expect("updated keymap is JSON")
}

macro_rules! add_binding_case {
    ($name:ident, $keystrokes:expr, $action:expr, $context:expr, $args:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let keystrokes = parse_keystrokes($keystrokes);
            let value = update_keymap_value(
                "[]",
                KeybindUpdateOperation::add(KeybindUpdateTarget {
                    context: $context,
                    keystrokes: &keystrokes,
                    action_name: $action,
                    action_arguments: $args,
                }),
                &[],
            );
            let sections = value.as_array().expect("array");
            assert_eq!(sections.len(), 1);
            let section = &sections[0];
            let bindings = section["bindings"].as_object().expect("bindings object");
            assert_eq!(bindings.len(), 1);
            let (keystroke_text, action_value) = bindings.iter().next().expect("binding");
            assert_eq!(keystroke_text, &canonical_keystrokes($keystrokes));
            assert_eq!(action_value, &json!($expected));
            if let Some(context) = $context {
                assert_eq!(section["context"], json!(context));
            } else {
                assert!(section.get("context").is_none());
            }
        }
    };
}

add_binding_case!(
    update_add_plain_keystroke,
    "ctrl-a",
    "zed::SomeAction",
    None::<&str>,
    None,
    "zed::SomeAction"
);
add_binding_case!(
    update_add_chord_keystroke,
    "cmd-k cmd-s",
    "workspace::Save",
    None::<&str>,
    None,
    "workspace::Save"
);
add_binding_case!(
    update_add_function_key_keystroke,
    "f12",
    "editor::GoToDefinition",
    None::<&str>,
    None,
    "editor::GoToDefinition"
);
add_binding_case!(
    update_add_shifted_symbol_keystroke,
    "ctrl-shift-4",
    "workspace::Copy",
    None::<&str>,
    None,
    "workspace::Copy"
);
add_binding_case!(
    update_add_with_context,
    "ctrl-b",
    "workspace::Open",
    Some("Workspace"),
    None,
    "workspace::Open"
);
add_binding_case!(
    update_add_with_complex_context,
    "cmd-k c",
    "pane::Split",
    Some("Workspace > Editor && file_extension == rs"),
    None,
    "pane::Split"
);
add_binding_case!(
    update_add_with_empty_action_arguments,
    "ctrl-c",
    "editor::Copy",
    None::<&str>,
    Some(""),
    "editor::Copy"
);
add_binding_case!(
    update_add_with_boolean_action_arguments,
    "tab",
    "editor::Indent",
    None::<&str>,
    Some("true"),
    json!(["editor::Indent", true])
);
add_binding_case!(
    update_add_with_object_action_arguments,
    "ctrl-t",
    "editor::Move",
    None::<&str>,
    Some(r#"{"line": 3}"#),
    json!(["editor::Move", {"line": 3}])
);
add_binding_case!(
    update_add_with_array_action_arguments,
    "ctrl-l",
    "editor::Move",
    Some("Editor"),
    Some("[1, 2, 3]"),
    json!(["editor::Move", [1, 2, 3]])
);
add_binding_case!(
    update_add_with_string_action_arguments,
    "ctrl-g",
    "editor::Move",
    None::<&str>,
    Some(r#""sideways""#),
    json!(["editor::Move", "sideways"])
);

#[test]
fn update_add_to_existing_file_appends_section() {
    let keymap = r#"[
        {
            "bindings": {
                "ctrl-a": "zed::SomeAction"
            }
        }
    ]"#;
    let keystrokes = parse_keystrokes("ctrl-b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::add(KeybindUpdateTarget {
            context: None,
            keystrokes: &keystrokes,
            action_name: "zed::OtherAction",
            action_arguments: None,
        }),
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0]["bindings"]["ctrl-a"], json!("zed::SomeAction"));
    assert_eq!(sections[1]["bindings"]["ctrl-b"], json!("zed::OtherAction"));
}

#[test]
fn update_replace_user_binding_same_context_rewrites_in_place() {
    let keymap = r#"[
        {
            "bindings": {
                "ctrl-a": "zed::SomeAction",
                "ctrl-z": "zed::Undo"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-a");
    let source_keys = parse_keystrokes("ctrl-b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "zed::SomeAction",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 1);
    let bindings = sections[0]["bindings"].as_object().expect("bindings");
    assert!(!bindings.contains_key("ctrl-a"));
    assert_eq!(bindings.get("ctrl-b"), Some(&json!("zed::OtherAction")));
    assert_eq!(bindings.get("ctrl-z"), Some(&json!("zed::Undo")));
}

#[test]
fn update_replace_user_binding_with_arguments_writes_array() {
    let keymap = r#"[
        {
            "bindings": {
                "ctrl-a": "zed::SomeAction"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-a");
    let source_keys = parse_keystrokes("ctrl-b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "zed::SomeAction",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: Some(r#"{"foo": "bar"}"#),
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    assert_eq!(
        value[0]["bindings"]["ctrl-b"],
        json!(["zed::OtherAction", {"foo": "bar"}])
    );
}

#[test]
fn update_replace_user_binding_context_change_with_multiple_entries_moves_binding() {
    let keymap = r#"[
        {
            "context": "SomeContext",
            "bindings": {
                "a": "foo::bar",
                "b": "baz::qux"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("a");
    let source_keys = parse_keystrokes("c");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: Some("SomeContext"),
                keystrokes: &target_keys,
                action_name: "foo::bar",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: Some("OtherContext"),
                keystrokes: &source_keys,
                action_name: "foo::baz",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[0]["bindings"]["b"], json!("baz::qux"));
    assert!(sections[0]["bindings"].get("a").is_none());
    assert_eq!(sections[1]["context"], json!("OtherContext"));
    assert_eq!(sections[1]["bindings"]["c"], json!("foo::baz"));
}

#[test]
fn update_replace_user_binding_context_change_single_entry_updates_section() {
    let keymap = r#"[
        {
            "context": "SomeContext",
            "bindings": {
                "a": "foo::bar"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("a");
    let source_keys = parse_keystrokes("c");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: Some("SomeContext"),
                keystrokes: &target_keys,
                action_name: "foo::bar",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: Some("OtherContext"),
                keystrokes: &source_keys,
                action_name: "foo::baz",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0]["context"], json!("OtherContext"));
    assert_eq!(sections[0]["bindings"]["c"], json!("foo::baz"));
}

#[test]
fn update_replace_user_binding_missing_creates_appended_binding() {
    let keymap = r#"[
        {
            "bindings": {
                "ctrl-a": "zed::SomeAction"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-q");
    let source_keys = parse_keystrokes("ctrl-b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "zed::Missing",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[1]["bindings"]["ctrl-b"], json!("zed::OtherAction"));
}

#[test]
fn update_replace_default_binding_same_keystroke_adds_binding_without_unbind() {
    let keymap = r#"[
        {
            "bindings": {
                "ctrl-a": "zed::SomeAction"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-a");
    let source_keys = parse_keystrokes("ctrl-a");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "zed::SomeAction",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::Default,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert!(
        sections
            .iter()
            .all(|section| section.get("unbind").is_none())
    );
    assert_eq!(sections[1]["bindings"]["ctrl-a"], json!("zed::OtherAction"));
}

#[test]
fn update_replace_default_binding_different_keystroke_adds_suppression_unbind() {
    let keymap = r#"[
        {
            "context": "Editor",
            "bindings": {
                "ctrl-a": "zed::SomeAction"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-a");
    let source_keys = parse_keystrokes("ctrl-b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: Some("Editor"),
                keystrokes: &target_keys,
                action_name: "zed::SomeAction",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: Some("Editor"),
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::Default,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[1]["bindings"]["ctrl-b"], json!("zed::OtherAction"));
    assert_eq!(sections[2]["context"], json!("Editor"));
    assert_eq!(sections[2]["unbind"]["ctrl-a"], json!("zed::SomeAction"));
}

#[test]
fn update_remove_user_binding_removes_entry() {
    let keymap = r#"[
        {
            "context": "SomeContext",
            "bindings": {
                "a": "foo::bar",
                "c": "foo::baz"
            }
        }
    ]"#;
    let keys = parse_keystrokes("a");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: Some("SomeContext"),
                keystrokes: &keys,
                action_name: "foo::bar",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let bindings = value[0]["bindings"].as_object().expect("bindings");
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings.get("c"), Some(&json!("foo::baz")));
}

#[test]
fn update_remove_user_binding_removes_only_entry_section() {
    let keymap = r#"[
        {
            "bindings": {
                "a": "foo::bar"
            }
        },
        {
            "bindings": {
                "b": "foo::baz"
            }
        }
    ]"#;
    let keys = parse_keystrokes("a");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &keys,
                action_name: "foo::bar",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0]["bindings"]["b"], json!("foo::baz"));
}

#[test]
fn update_remove_user_binding_with_arguments_matches_input() {
    let keymap = r#"[
        {
            "bindings": {
                "a": ["foo::bar", true],
                "b": "foo::baz"
            }
        }
    ]"#;
    let keys = parse_keystrokes("a");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &keys,
                action_name: "foo::bar",
                action_arguments: Some("true"),
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let bindings = value[0]["bindings"].as_object().expect("bindings");
    assert_eq!(bindings.len(), 1);
    assert!(bindings.contains_key("b"));
}

#[test]
fn update_remove_user_binding_missing_is_error() {
    let keymap = r#"[
        {
            "bindings": {
                "a": "foo::bar"
            }
        }
    ]"#;
    let keys = parse_keystrokes("b");
    let result = KeymapFile::update_keybinding(
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &keys,
                action_name: "foo::bar",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        keymap.to_string(),
        4,
        &DummyKeyboardMapper,
        &HashMap::default(),
    );
    let error = result.expect_err("missing binding should fail");
    assert!(
        error
            .to_string()
            .contains("Failed to find keybinding to remove")
    );
}

#[test]
fn update_remove_non_user_binding_creates_unbind_entry() {
    let keymap = r#"[
        {
            "context": "Editor",
            "bindings": {
                "a": "foo::bar"
            }
        }
    ]"#;
    let keys = parse_keystrokes("a");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: Some("Editor"),
                keystrokes: &keys,
                action_name: "foo::bar",
                action_arguments: Some("true"),
            },
            target_keybind_source: KeybindSource::Default,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[1]["context"], json!("Editor"));
    assert_eq!(sections[1]["unbind"]["a"], json!(["foo::bar", true]));
}

#[test]
fn update_add_inherits_use_key_equivalents_from_source() {
    let keymap = r#"[
        {
            "context": "SomeOtherContext",
            "use_key_equivalents": true,
            "bindings": {
                "b": "foo::bar"
            }
        }
    ]"#;
    let source_keys = parse_keystrokes("a");
    let from_keys = parse_keystrokes("b");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Add {
            source: KeybindUpdateTarget {
                context: Some("SomeContext"),
                keystrokes: &source_keys,
                action_name: "foo::baz",
                action_arguments: Some("true"),
            },
            from: Some(KeybindUpdateTarget {
                context: Some("SomeOtherContext"),
                keystrokes: &from_keys,
                action_name: "foo::bar",
                action_arguments: None,
            }),
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 2);
    assert_eq!(sections[1]["use_key_equivalents"], json!(true));
    assert_eq!(sections[1]["bindings"]["a"], json!(["foo::baz", true]));
}

#[test]
fn update_invalid_keymap_contents_is_error() {
    let keys = parse_keystrokes("ctrl-a");
    let result = KeymapFile::update_keybinding(
        KeybindUpdateOperation::add(KeybindUpdateTarget {
            context: None,
            keystrokes: &keys,
            action_name: "zed::SomeAction",
            action_arguments: None,
        }),
        "[{".to_string(),
        4,
        &DummyKeyboardMapper,
        &HashMap::default(),
    );
    assert!(result.is_err());
}

#[test]
fn update_invalid_action_arguments_is_error() {
    let keys = parse_keystrokes("ctrl-a");
    let result = KeymapFile::update_keybinding(
        KeybindUpdateOperation::add(KeybindUpdateTarget {
            context: None,
            keystrokes: &keys,
            action_name: "zed::SomeAction",
            action_arguments: Some("{not json"),
        }),
        "[]".to_string(),
        4,
        &DummyKeyboardMapper,
        &HashMap::default(),
    );
    assert!(result.is_err());
}

#[test]
fn update_deprecated_alias_is_matched_for_removal() {
    let keymap = r#"[
        {
            "bindings": {
                "alt-cmd-shift-c": "editor::CopyRelativePath",
                "a": "foo::Bar"
            }
        }
    ]"#;
    let keys = parse_keystrokes("alt-cmd-shift-c");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &keys,
                action_name: "workspace::CopyRelativePath",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[("editor::CopyRelativePath", "workspace::CopyRelativePath")],
    );
    let bindings = value[0]["bindings"].as_object().expect("bindings");
    assert_eq!(bindings.len(), 1);
    assert!(bindings.contains_key("a"));
}

#[test]
fn update_deprecated_alias_is_matched_for_replacement() {
    let keymap = r#"[
        {
            "bindings": {
                "alt-cmd-shift-c": "editor::CopyRelativePath"
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("alt-cmd-shift-c");
    let source_keys = parse_keystrokes("ctrl-alt-c");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "workspace::CopyRelativePath",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "workspace::CopyRelativePath",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[("editor::CopyRelativePath", "workspace::CopyRelativePath")],
    );
    let bindings = value[0]["bindings"].as_object().expect("bindings");
    assert_eq!(bindings.len(), 1);
    assert_eq!(
        bindings.get("ctrl-alt-c"),
        Some(&json!("workspace::CopyRelativePath"))
    );
}

#[test]
fn update_preserves_comments_around_binding() {
    let keymap = r#"[
        {
            "bindings": {
                // some comment
                "ctrl-a": "zed::SomeAction"
                // some other comment
            }
        }
    ]"#;
    let target_keys = parse_keystrokes("ctrl-a");
    let source_keys = parse_keystrokes("ctrl-b");
    let result = KeymapFile::update_keybinding(
        KeybindUpdateOperation::Replace {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &target_keys,
                action_name: "zed::SomeAction",
                action_arguments: None,
            },
            source: KeybindUpdateTarget {
                context: None,
                keystrokes: &source_keys,
                action_name: "zed::OtherAction",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        keymap.to_string(),
        4,
        &DummyKeyboardMapper,
        &HashMap::default(),
    )
    .expect("update succeeds");
    assert!(result.contains("// some comment"));
    assert!(result.contains("// some other comment"));
    assert!(result.contains("\"ctrl-b\""));
}

#[test]
fn update_remove_duplicate_binding_removes_one_section() {
    let keymap = r#"[
        {
            "bindings": {
                "alt-cmd-shift-c": "workspace::CopyRelativePath"
            }
        },
        {
            "bindings": {
                "alt-cmd-shift-c": "workspace::CopyRelativePath"
            }
        }
    ]"#;
    let keys = parse_keystrokes("alt-cmd-shift-c");
    let value = update_keymap_value(
        keymap,
        KeybindUpdateOperation::Remove {
            target: KeybindUpdateTarget {
                context: None,
                keystrokes: &keys,
                action_name: "workspace::CopyRelativePath",
                action_arguments: None,
            },
            target_keybind_source: KeybindSource::User,
        },
        &[],
    );
    let sections = value.as_array().expect("array");
    assert_eq!(sections.len(), 1);
    assert_eq!(
        sections[0]["bindings"]["alt-cmd-shift-c"],
        json!("workspace::CopyRelativePath")
    );
}

#[test]
fn keybind_source_names_are_stable() {
    assert_eq!(KeybindSource::User.name(), "User");
    assert_eq!(KeybindSource::Default.name(), "Default");
    assert_eq!(KeybindSource::Base.name(), "Base");
    assert_eq!(KeybindSource::Unknown.name(), "Unknown");
}

#[test]
fn keybind_source_meta_roundtrips_for_known_sources() {
    for source in [
        KeybindSource::User,
        KeybindSource::Default,
        KeybindSource::Base,
    ] {
        let meta = source.meta();
        assert_eq!(KeybindSource::from_meta(meta), source);
        assert_eq!(KeybindSource::from(meta), source);
    }
}

#[test]
fn keybind_source_unknown_meta_maps_to_unknown() {
    let meta = KeybindSource::Unknown.meta();
    assert_eq!(KeybindSource::from_meta(meta), KeybindSource::Unknown);
}

#[test]
fn keybind_source_ordering_is_preserved() {
    assert!(KeybindSource::User < KeybindSource::Base);
    assert!(KeybindSource::Base < KeybindSource::Default);
    assert!(KeybindSource::Default < KeybindSource::Unknown);
}

#[test]
fn content_font_style_normal_converts() {
    assert_eq!(
        FontStyleContent::Normal.into_gpui(),
        gpui::FontStyle::Normal
    );
}

#[test]
fn content_font_style_italic_converts() {
    assert_eq!(
        FontStyleContent::Italic.into_gpui(),
        gpui::FontStyle::Italic
    );
}

#[test]
fn content_font_style_oblique_converts() {
    assert_eq!(
        FontStyleContent::Oblique.into_gpui(),
        gpui::FontStyle::Oblique
    );
}

macro_rules! font_weight_test {
    ($name:ident, $input:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(FontWeightContent($input).into_gpui().0, $expected);
        }
    };
}

font_weight_test!(font_weight_clamps_low_value, 0.0, 100.0);
font_weight_test!(font_weight_clamps_negative_value, -250.0, 100.0);
font_weight_test!(font_weight_preserves_minimum, 100.0, 100.0);
font_weight_test!(font_weight_preserves_regular, 400.0, 400.0);
font_weight_test!(font_weight_preserves_semibold, 600.0, 600.0);
font_weight_test!(font_weight_preserves_maximum, 900.0, 900.0);
font_weight_test!(font_weight_clamps_high_value, 950.0, 900.0);
font_weight_test!(font_weight_clamps_very_high_value, 9999.0, 900.0);

#[test]
fn content_window_background_opaque_converts() {
    assert_eq!(
        WindowBackgroundContent::Opaque.into_gpui(),
        gpui::WindowBackgroundAppearance::Opaque
    );
}

#[test]
fn content_window_background_transparent_converts() {
    assert_eq!(
        WindowBackgroundContent::Transparent.into_gpui(),
        gpui::WindowBackgroundAppearance::Transparent
    );
}

#[test]
fn content_window_background_blurred_converts() {
    assert_eq!(
        WindowBackgroundContent::Blurred.into_gpui(),
        gpui::WindowBackgroundAppearance::Blurred
    );
}

#[test]
fn content_window_background_mica_converts() {
    assert_eq!(
        WindowBackgroundContent::MicaBackdrop.into_gpui(),
        gpui::WindowBackgroundAppearance::MicaBackdrop
    );
}

#[test]
fn content_window_background_mica_alt_converts() {
    assert_eq!(
        WindowBackgroundContent::MicaAltBackdrop.into_gpui(),
        gpui::WindowBackgroundAppearance::MicaAltBackdrop
    );
}

#[test]
fn content_modifiers_converts_each_flag() {
    let converted = ModifiersContent {
        control: true,
        alt: false,
        shift: true,
        platform: false,
        function: true,
    }
    .into_gpui();
    assert!(converted.control);
    assert!(!converted.alt);
    assert!(converted.shift);
    assert!(!converted.platform);
    assert!(converted.function);
}

#[test]
fn content_modifiers_all_unset_converts() {
    let converted = ModifiersContent {
        control: false,
        alt: false,
        shift: false,
        platform: false,
        function: false,
    }
    .into_gpui();
    assert!(!converted.modified());
}

#[test]
fn content_modifiers_all_set_converts() {
    let converted = ModifiersContent {
        control: true,
        alt: true,
        shift: true,
        platform: true,
        function: true,
    }
    .into_gpui();
    assert!(
        converted.control
            && converted.alt
            && converted.shift
            && converted.platform
            && converted.function
    );
}

#[test]
fn content_font_size_converts_to_pixels() {
    assert_eq!(FontSize(13.5).into_gpui(), gpui::px(13.5));
}

#[test]
fn content_pixel_setting_converts_to_pixels() {
    assert_eq!(PixelSetting(24.0).into_gpui(), gpui::px(24.0));
}

#[test]
fn content_font_family_converts_to_shared_string() {
    let family = FontFamilyName(Arc::from("Zed Mono"));
    assert_eq!(family.into_gpui().to_string(), "Zed Mono");
}

#[test]
fn content_font_features_converts_entries() {
    let mut features = IndexMap::default();
    features.insert("liga".to_string(), 1);
    features.insert("calt".to_string(), 0);
    let converted = FontFeaturesContent(features).into_gpui();
    assert_eq!(converted.0.len(), 2);
    assert_eq!(
        converted
            .0
            .iter()
            .find(|(name, _)| name == "liga")
            .map(|(_, value)| *value),
        Some(1)
    );
    assert_eq!(
        converted
            .0
            .iter()
            .find(|(name, _)| name == "calt")
            .map(|(_, value)| *value),
        Some(0)
    );
}

#[test]
fn content_font_features_empty_converts() {
    let converted = FontFeaturesContent(IndexMap::default()).into_gpui();
    assert!(converted.0.is_empty());
}

#[test]
fn editorconfig_parse_root_flag() {
    let parsed: Editorconfig = "root = true\n[*]\nindent_size = 4\n"
        .parse()
        .expect("parses");
    assert!(parsed.is_root);
    assert_eq!(parsed.sections.len(), 1);
}

#[test]
fn editorconfig_parse_non_root_flag() {
    let parsed: Editorconfig = "[*]\nindent_size = 4\n".parse().expect("parses");
    assert!(!parsed.is_root);
    assert_eq!(parsed.sections.len(), 1);
}

#[test]
fn editorconfig_parse_multiple_sections() {
    let parsed: Editorconfig = "[*.rs]\nindent_size = 4\n[*.js]\nindent_size = 2\n"
        .parse()
        .expect("parses");
    assert_eq!(parsed.sections.len(), 2);
}

#[test]
fn editorconfig_parse_root_only_has_no_sections() {
    let parsed: Editorconfig = "root = true\n".parse().expect("parses");
    assert!(parsed.is_root);
    assert_eq!(parsed.sections.len(), 0);
}

fn editorconfig_store_with(content: &str) -> EditorconfigStore {
    let mut store = EditorconfigStore::default();
    let worktree_id = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(Arc::from(RelPath::empty()));
    store
        .set_configs(worktree_id, root, Some(content))
        .expect("valid editorconfig");
    store
}

fn properties_for(store: &EditorconfigStore, path: &str) -> ec4rs::Properties {
    let rel_path = RelPath::from_unix_str(path).expect("valid relative path");
    store
        .properties(WorktreeId::from_usize(1), rel_path)
        .expect("properties exist")
}

macro_rules! editorconfig_indent_size_test {
    ($name:ident, $content:expr, $path:expr, $expected:expr) => {
        #[test]
        fn $name() {
            let store = editorconfig_store_with($content);
            let properties = properties_for(&store, $path);
            assert_eq!(
                properties.get::<IndentSize>().ok(),
                Some(IndentSize::Value($expected))
            );
        }
    };
}

editorconfig_indent_size_test!(
    editorconfig_indent_size_four_for_rust,
    "root = true\n[*.rs]\nindent_size = 4\n",
    "src/main.rs",
    4
);
editorconfig_indent_size_test!(
    editorconfig_indent_size_two_for_rust,
    "root = true\n[*.rs]\nindent_size = 2\n",
    "src/lib.rs",
    2
);
editorconfig_indent_size_test!(
    editorconfig_indent_size_eight_for_python,
    "root = true\n[*.py]\nindent_size = 8\n",
    "tool.py",
    8
);
editorconfig_indent_size_test!(
    editorconfig_indent_size_three_for_markdown,
    "root = true\n[*.md]\nindent_size = 3\n",
    "README.md",
    3
);
editorconfig_indent_size_test!(
    editorconfig_indent_size_glob_star,
    "root = true\n[*]\nindent_size = 6\n",
    "anything.txt",
    6
);
editorconfig_indent_size_test!(
    editorconfig_indent_size_typescript_glob,
    "root = true\n[*.ts]\nindent_size = 2\n",
    "app.ts",
    2
);

macro_rules! editorconfig_property_test {
    ($name:ident, $content:expr, $path:expr, $ty:ty, $expected:expr) => {
        #[test]
        fn $name() {
            let store = editorconfig_store_with($content);
            let properties = properties_for(&store, $path);
            assert_eq!(properties.get::<$ty>().ok(), Some($expected));
        }
    };
}

#[test]
fn editorconfig_indent_style_spaces() {
    let store = editorconfig_store_with("root = true\n[*]\nindent_style = space\n");
    let properties = properties_for(&store, "a.rs");
    assert!(
        properties
            .get::<IndentStyle>()
            .ok()
            .is_some_and(|style| style != IndentStyle::Tabs)
    );
}
editorconfig_property_test!(
    editorconfig_indent_style_tabs,
    "root = true\n[*]\nindent_style = tab\n",
    "a.rs",
    IndentStyle,
    IndentStyle::Tabs
);
editorconfig_property_test!(
    editorconfig_tab_width_four,
    "root = true\n[*]\ntab_width = 4\n",
    "a.rs",
    TabWidth,
    TabWidth::Value(4)
);
editorconfig_property_test!(
    editorconfig_tab_width_eight,
    "root = true\n[*]\ntab_width = 8\n",
    "a.rs",
    TabWidth,
    TabWidth::Value(8)
);
editorconfig_property_test!(
    editorconfig_end_of_line_lf,
    "root = true\n[*]\nend_of_line = lf\n",
    "a.rs",
    EndOfLine,
    EndOfLine::Lf
);
editorconfig_property_test!(
    editorconfig_end_of_line_crlf,
    "root = true\n[*]\nend_of_line = crlf\n",
    "a.rs",
    EndOfLine,
    EndOfLine::CrLf
);
editorconfig_property_test!(
    editorconfig_end_of_line_cr,
    "root = true\n[*]\nend_of_line = cr\n",
    "a.rs",
    EndOfLine,
    EndOfLine::Cr
);
editorconfig_property_test!(
    editorconfig_max_line_length_100,
    "root = true\n[*]\nmax_line_length = 100\n",
    "a.rs",
    MaxLineLen,
    MaxLineLen::Value(100)
);
editorconfig_property_test!(
    editorconfig_max_line_length_off,
    "root = true\n[*]\nmax_line_length = off\n",
    "a.rs",
    MaxLineLen,
    MaxLineLen::Off
);
editorconfig_property_test!(
    editorconfig_final_newline_true,
    "root = true\n[*]\ninsert_final_newline = true\n",
    "a.rs",
    FinalNewline,
    FinalNewline::Value(true)
);
editorconfig_property_test!(
    editorconfig_final_newline_false,
    "root = true\n[*]\ninsert_final_newline = false\n",
    "a.rs",
    FinalNewline,
    FinalNewline::Value(false)
);
editorconfig_property_test!(
    editorconfig_trim_trailing_ws_true,
    "root = true\n[*]\ntrim_trailing_whitespace = true\n",
    "a.rs",
    TrimTrailingWs,
    TrimTrailingWs::Value(true)
);
editorconfig_property_test!(
    editorconfig_trim_trailing_ws_false,
    "root = true\n[*]\ntrim_trailing_whitespace = false\n",
    "a.rs",
    TrimTrailingWs,
    TrimTrailingWs::Value(false)
);

#[test]
fn editorconfig_properties_none_without_configs() {
    let store = EditorconfigStore::default();
    let path = RelPath::from_unix_str("src/main.rs").expect("valid relative path");
    assert_eq!(store.properties(WorktreeId::from_usize(1), path), None);
}

#[test]
fn editorconfig_nested_config_overrides_parent() {
    let mut store = EditorconfigStore::default();
    let worktree_id = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree_id,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n[*]\nindent_size = 4\n"),
        )
        .expect("valid parent config");
    store
        .set_configs(
            worktree_id,
            LocalSettingsPath::InWorktree(Arc::from(
                RelPath::from_unix_str("src").expect("valid path"),
            )),
            Some("[*.rs]\nindent_size = 2\n"),
        )
        .expect("valid child config");
    let properties = properties_for(&store, "src/main.rs");
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(2))
    );
}

#[test]
fn editorconfig_nested_config_does_not_apply_to_sibling() {
    let mut store = EditorconfigStore::default();
    let worktree_id = WorktreeId::from_usize(1);
    store
        .set_configs(
            worktree_id,
            LocalSettingsPath::InWorktree(Arc::from(RelPath::empty())),
            Some("root = true\n[*]\nindent_size = 4\n"),
        )
        .expect("valid parent config");
    store
        .set_configs(
            worktree_id,
            LocalSettingsPath::InWorktree(Arc::from(
                RelPath::from_unix_str("src").expect("valid path"),
            )),
            Some("[*.rs]\nindent_size = 2\n"),
        )
        .expect("valid child config");
    let properties = properties_for(&store, "tests/main.rs");
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(4))
    );
}

#[test]
fn editorconfig_irrelevant_properties_are_dropped() {
    let store = editorconfig_store_with(
        "root = true\n[*]\nindent_size = 4\ncurly_bracket_next_line = true\n",
    );
    let properties = properties_for(&store, "main.rs");
    assert_eq!(
        properties
            .get_raw_for_key("curly_bracket_next_line")
            .into_option(),
        None
    );
}

#[test]
fn editorconfig_removing_config_clears_properties() {
    let mut store = EditorconfigStore::default();
    let worktree_id = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(Arc::from(RelPath::empty()));
    store
        .set_configs(
            worktree_id,
            root.clone(),
            Some("root = true\n[*]\nindent_size = 4\n"),
        )
        .expect("valid config");
    let path = RelPath::from_unix_str("a.rs").expect("valid path");
    assert!(store.properties(worktree_id, path).is_some());
    store
        .set_configs(worktree_id, root, None)
        .expect("removal succeeds");
    assert_eq!(store.properties(worktree_id, path), None);
}

#[test]
fn editorconfig_removing_worktree_clears_properties() {
    let mut store = editorconfig_store_with("root = true\n[*]\nindent_size = 4\n");
    store.remove_for_worktree(WorktreeId::from_usize(1));
    let path = RelPath::from_unix_str("a.rs").expect("valid path");
    assert_eq!(store.properties(WorktreeId::from_usize(1), path), None);
}

#[test]
fn editorconfig_replacing_config_updates_properties() {
    let mut store = EditorconfigStore::default();
    let worktree_id = WorktreeId::from_usize(1);
    let root = LocalSettingsPath::InWorktree(Arc::from(RelPath::empty()));
    store
        .set_configs(
            worktree_id,
            root.clone(),
            Some("root = true\n[*]\nindent_size = 4\n"),
        )
        .expect("valid config");
    store
        .set_configs(
            worktree_id,
            root,
            Some("root = true\n[*]\nindent_size = 8\n"),
        )
        .expect("valid replacement");
    let properties = properties_for(&store, "a.rs");
    assert_eq!(
        properties.get::<IndentSize>().ok(),
        Some(IndentSize::Value(8))
    );
}

#[test]
fn editorconfig_invalid_content_returns_error() {
    let mut store = EditorconfigStore::default();
    let path = LocalSettingsPath::InWorktree(Arc::from(RelPath::empty()));
    let result = store.set_configs(
        WorktreeId::from_usize(1),
        path,
        Some("[unterminated\nindent_size = 4\n"),
    );
    assert!(result.is_err());
}

fn parse_vscode(content: &str) -> SettingsContent {
    VsCodeSettings::from_str(content, VsCodeSettingsSource::VsCode)
        .expect("vscode settings parse")
        .settings_content()
}

macro_rules! vscode_bool_test {
    ($name:ident, $key:expr, $value:expr, $accessor:expr) => {
        #[test]
        fn $name() {
            for value in [true, false] {
                let content = format!(r#"{{"{}": {}}}"#, $key, value);
                let imported = parse_vscode(&content);
                let accessor: fn(&SettingsContent) -> Option<bool> = $accessor;
                assert_eq!(accessor(&imported), Some(value), "key {}", $key);
            }
        }
    };
}

#[test]
fn vscode_import_sets_vscode_base_keymap() {
    let imported = parse_vscode("{}");
    assert_eq!(imported.base_keymap, Some(BaseKeymapContent::VSCode));
}

#[test]
fn vscode_import_cursor_source_sets_vscode_base_keymap() {
    let imported = VsCodeSettings::from_str("{}", VsCodeSettingsSource::Cursor)
        .expect("cursor settings parse")
        .settings_content();
    assert_eq!(imported.base_keymap, Some(BaseKeymapContent::VSCode));
}

#[test]
fn vscode_import_rejects_invalid_json() {
    assert!(VsCodeSettings::from_str("{", VsCodeSettingsSource::VsCode).is_err());
}

#[test]
fn vscode_source_display_names() {
    assert_eq!(VsCodeSettingsSource::VsCode.to_string(), "VS Code");
    assert_eq!(VsCodeSettingsSource::Cursor.to_string(), "Cursor");
}

vscode_bool_test!(
    vscode_import_parameter_hints_enabled,
    "editor.parameterHints.enabled",
    true,
    |c| c.editor.auto_signature_help
);
vscode_bool_test!(
    vscode_import_language_detection,
    "workbench.editor.languageDetection",
    true,
    |c| c.editor.language_detection
);
vscode_bool_test!(vscode_import_links, "editor.links", true, |c| c
    .editor
    .lsp_document_links);
vscode_bool_test!(
    vscode_import_rounded_selection,
    "editor.roundedSelection",
    true,
    |c| c.editor.rounded_selection
);
vscode_bool_test!(
    vscode_import_mouse_wheel_zoom,
    "editor.mouseWheelZoom",
    true,
    |c| c.editor.mouse_wheel_zoom
);
vscode_bool_test!(
    vscode_import_selection_highlight,
    "editor.selectionHighlight",
    true,
    |c| c.editor.selection_highlight
);
vscode_bool_test!(
    vscode_import_smartcase_search,
    "search.smartCase",
    true,
    |c| c.editor.use_smartcase_search
);
vscode_bool_test!(vscode_import_git_enabled, "git.enabled", true, |c| c
    .git_panel
    .as_ref()
    .and_then(|g| g.button));
vscode_bool_test!(
    vscode_import_include_ignored,
    "search.useIgnoreFiles",
    true,
    |c| c.editor.search.as_ref().and_then(|s| s.include_ignored)
);
vscode_bool_test!(
    vscode_import_search_on_type,
    "search.searchOnType",
    true,
    |c| c.editor.search.as_ref().and_then(|s| s.search_on_type)
);
vscode_bool_test!(
    vscode_import_enable_preview,
    "workbench.editor.enablePreview",
    true,
    |c| c.preview_tabs.as_ref().and_then(|p| p.enabled)
);
vscode_bool_test!(
    vscode_import_preview_from_quick_open,
    "workbench.editor.enablePreviewFromQuickOpen",
    true,
    |c| c
        .preview_tabs
        .as_ref()
        .and_then(|p| p.enable_preview_from_file_finder)
);
vscode_bool_test!(
    vscode_import_preview_from_code_navigation,
    "workbench.editor.enablePreviewFromCodeNavigation",
    true,
    |c| c
        .preview_tabs
        .as_ref()
        .and_then(|p| p.enable_keep_preview_on_code_navigation)
);
vscode_bool_test!(
    vscode_import_compact_folders,
    "explorer.compactFolders",
    true,
    |c| c.project_panel.as_ref().and_then(|p| p.auto_fold_dirs)
);
vscode_bool_test!(
    vscode_import_auto_reveal,
    "explorer.autoReveal",
    true,
    |c| c.project_panel.as_ref().and_then(|p| p.auto_reveal_entries)
);
vscode_bool_test!(
    vscode_import_exclude_gitignore,
    "explorer.excludeGitIgnore",
    true,
    |c| c.project_panel.as_ref().and_then(|p| p.hide_gitignore)
);
vscode_bool_test!(
    vscode_import_tab_show_icons,
    "workbench.editor.showIcons",
    true,
    |c| c.tabs.as_ref().and_then(|t| t.file_icons)
);
vscode_bool_test!(
    vscode_import_terminal_copy_on_selection,
    "terminal.integrated.copyOnSelection",
    true,
    |c| c.terminal.as_ref().and_then(|t| t.copy_on_select)
);
vscode_bool_test!(
    vscode_import_terminal_option_as_meta,
    "terminal.integrated.macOptionIsMeta",
    true,
    |c| c.terminal.as_ref().and_then(|t| t.option_as_meta)
);
vscode_bool_test!(
    vscode_import_reveal_if_open,
    "workbench.editor.revealIfOpen",
    true,
    |c| c.workspace.reveal_if_open
);
vscode_bool_test!(
    vscode_import_restore_view_state,
    "workbench.editor.restoreViewState",
    true,
    |c| c.workspace.restore_on_file_reopen
);
vscode_bool_test!(vscode_import_native_tabs, "window.nativeTabs", true, |c| c
    .workspace
    .use_system_window_tabs);
vscode_bool_test!(
    vscode_import_format_on_paste,
    "editor.formatOnPaste",
    true,
    |c| c.project.all_languages.defaults.auto_indent_on_paste
);
vscode_bool_test!(
    vscode_import_final_newline,
    "files.insertFinalNewline",
    true,
    |c| c
        .project
        .all_languages
        .defaults
        .ensure_final_newline_on_save
);
vscode_bool_test!(
    vscode_import_trim_trailing_whitespace,
    "editor.trimAutoWhitespace",
    true,
    |c| c
        .project
        .all_languages
        .defaults
        .remove_trailing_whitespace_on_save
);
vscode_bool_test!(
    vscode_import_bracket_colorization,
    "editor.bracketPairColorization.enabled",
    true,
    |c| c.project.all_languages.defaults.colorize_brackets
);
vscode_bool_test!(
    vscode_import_suggest_on_trigger,
    "editor.suggestOnTriggerCharacters",
    true,
    |c| c.project.all_languages.defaults.show_completions_on_input
);
vscode_bool_test!(
    vscode_import_format_on_type,
    "editor.formatOnType",
    true,
    |c| c.project.all_languages.defaults.use_on_type_format
);
vscode_bool_test!(
    vscode_import_inline_blame,
    "git.blame.editorDecoration.enabled",
    true,
    |c| c
        .git
        .as_ref()
        .and_then(|g| g.inline_blame.as_ref())
        .and_then(|b| b.enabled)
);

macro_rules! vscode_enum_test {
    ($name:ident, $key:expr, $value:expr, $expected:expr, $accessor:expr) => {
        #[test]
        fn $name() {
            let content = format!(r#"{{"{}": "{}"}}"#, $key, $value);
            let imported = parse_vscode(&content);
            let accessor: fn(&SettingsContent) -> Option<_> = $accessor;
            assert_eq!(accessor(&imported), Some($expected));
        }
    };
}

vscode_enum_test!(
    vscode_import_cursor_blink_blink,
    "editor.cursorBlinking",
    "blink",
    true,
    |c| c.editor.cursor_blink
);
vscode_enum_test!(
    vscode_import_cursor_blink_solid,
    "editor.cursorBlinking",
    "solid",
    false,
    |c| c.editor.cursor_blink
);
vscode_enum_test!(
    vscode_import_cursor_style_block,
    "editor.cursorStyle",
    "block",
    settings_content::CursorShape::Block,
    |c| c.editor.cursor_shape
);
vscode_enum_test!(
    vscode_import_cursor_style_hollow,
    "editor.cursorStyle",
    "block-outline",
    settings_content::CursorShape::Hollow,
    |c| c.editor.cursor_shape
);
vscode_enum_test!(
    vscode_import_cursor_style_bar,
    "editor.cursorStyle",
    "line",
    settings_content::CursorShape::Bar,
    |c| c.editor.cursor_shape
);
vscode_enum_test!(
    vscode_import_cursor_style_underline,
    "editor.cursorStyle",
    "underline",
    settings_content::CursorShape::Underline,
    |c| c.editor.cursor_shape
);
vscode_enum_test!(
    vscode_import_line_numbers_relative,
    "editor.lineNumbers",
    "relative",
    settings_content::RelativeLineNumbers::Enabled,
    |c| c.editor.relative_line_numbers
);
vscode_enum_test!(
    vscode_import_multi_cursor_cmd,
    "editor.multiCursorModifier",
    "ctrlCmd",
    settings_content::MultiCursorModifier::CmdOrCtrl,
    |c| c.editor.multi_cursor_modifier
);
vscode_enum_test!(
    vscode_import_multi_cursor_alt,
    "editor.multiCursorModifier",
    "alt",
    settings_content::MultiCursorModifier::Alt,
    |c| c.editor.multi_cursor_modifier
);
vscode_enum_test!(
    vscode_import_seed_query_always,
    "editor.find.seedSearchStringFromSelection",
    "always",
    settings_content::SeedQuerySetting::Always,
    |c| c.editor.seed_search_query_from_cursor
);
vscode_enum_test!(
    vscode_import_seed_query_selection,
    "editor.find.seedSearchStringFromSelection",
    "selection",
    settings_content::SeedQuerySetting::Selection,
    |c| c.editor.seed_search_query_from_cursor
);
vscode_enum_test!(
    vscode_import_seed_query_never,
    "editor.find.seedSearchStringFromSelection",
    "never",
    settings_content::SeedQuerySetting::Never,
    |c| c.editor.seed_search_query_from_cursor
);
vscode_enum_test!(
    vscode_import_tab_action_right,
    "workbench.editor.tabActionLocation",
    "right",
    settings_content::ClosePosition::Right,
    |c| c.tabs.as_ref().and_then(|t| t.close_position)
);
vscode_enum_test!(
    vscode_import_tab_action_left,
    "workbench.editor.tabActionLocation",
    "left",
    settings_content::ClosePosition::Left,
    |c| c.tabs.as_ref().and_then(|t| t.close_position)
);
#[test]
fn vscode_import_confirm_quit_always() {
    let imported = parse_vscode(r#"{"window.confirmBeforeClose": "always"}"#);
    assert_eq!(imported.workspace.confirm_quit, Some(true));
}

#[test]
fn vscode_import_confirm_quit_keyboard_only() {
    let imported = parse_vscode(r#"{"window.confirmBeforeClose": "keyboardOnly"}"#);
    assert_eq!(imported.workspace.confirm_quit, Some(true));
}

#[test]
fn vscode_import_confirm_quit_never() {
    let imported = parse_vscode(r#"{"window.confirmBeforeClose": "never"}"#);
    assert_eq!(imported.workspace.confirm_quit, Some(false));
}

#[test]
fn vscode_import_activate_on_close_history() {
    let imported = parse_vscode(r#"{"workbench.editor.focusRecentEditorAfterClose": true}"#);
    assert_eq!(
        imported.tabs.as_ref().and_then(|t| t.activate_on_close),
        Some(settings_content::ActivateOnClose::History)
    );
}

#[test]
fn vscode_import_activate_on_close_left_neighbour() {
    let imported = parse_vscode(r#"{"workbench.editor.focusRecentEditorAfterClose": false}"#);
    assert_eq!(
        imported.tabs.as_ref().and_then(|t| t.activate_on_close),
        Some(settings_content::ActivateOnClose::LeftNeighbour)
    );
}
vscode_enum_test!(
    vscode_import_sort_mode_directories,
    "explorer.sortOrder",
    "default",
    settings_content::ProjectPanelSortMode::DirectoriesFirst,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
);
vscode_enum_test!(
    vscode_import_sort_mode_mixed,
    "explorer.sortOrder",
    "mixed",
    settings_content::ProjectPanelSortMode::Mixed,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
);
vscode_enum_test!(
    vscode_import_sort_mode_files_first,
    "explorer.sortOrder",
    "filesFirst",
    settings_content::ProjectPanelSortMode::FilesFirst,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
);
vscode_enum_test!(
    vscode_import_sort_order_default,
    "explorer.sortOrderLexicographicOptions",
    "default",
    settings_content::ProjectPanelSortOrder::Default,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
);
vscode_enum_test!(
    vscode_import_sort_order_upper,
    "explorer.sortOrderLexicographicOptions",
    "upper",
    settings_content::ProjectPanelSortOrder::Upper,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
);
vscode_enum_test!(
    vscode_import_sort_order_lower,
    "explorer.sortOrderLexicographicOptions",
    "lower",
    settings_content::ProjectPanelSortOrder::Lower,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
);
vscode_enum_test!(
    vscode_import_sort_order_unicode,
    "explorer.sortOrderLexicographicOptions",
    "unicode",
    settings_content::ProjectPanelSortOrder::Unicode,
    |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
);
vscode_enum_test!(
    vscode_import_autosave_off,
    "files.autoSave",
    "off",
    settings_content::AutosaveSetting::Off,
    |c| c.workspace.autosave
);
vscode_enum_test!(
    vscode_import_autosave_on_focus,
    "files.autoSave",
    "onFocusChange",
    settings_content::AutosaveSetting::OnFocusChange,
    |c| c.workspace.autosave
);
vscode_enum_test!(
    vscode_import_autosave_on_window,
    "files.autoSave",
    "onWindowChange",
    settings_content::AutosaveSetting::OnWindowChange,
    |c| c.workspace.autosave
);
#[test]
fn vscode_import_fullscreen_native() {
    let imported = parse_vscode(r#"{"window.nativeFullScreen": true}"#);
    assert_eq!(
        imported.workspace.fullscreen_mode,
        Some(settings_content::FullscreenMode::Native)
    );
}

#[test]
fn vscode_import_fullscreen_simple() {
    let imported = parse_vscode(r#"{"window.nativeFullScreen": false}"#);
    assert_eq!(
        imported.workspace.fullscreen_mode,
        Some(settings_content::FullscreenMode::Simple)
    );
}
vscode_enum_test!(
    vscode_import_render_whitespace_boundary,
    "editor.renderWhitespace",
    "boundary",
    settings_content::ShowWhitespaceSetting::Boundary,
    |c| c.project.all_languages.defaults.show_whitespaces
);
vscode_enum_test!(
    vscode_import_render_whitespace_trailing,
    "editor.renderWhitespace",
    "trailing",
    settings_content::ShowWhitespaceSetting::Trailing,
    |c| c.project.all_languages.defaults.show_whitespaces
);
vscode_enum_test!(
    vscode_import_render_whitespace_selection,
    "editor.renderWhitespace",
    "selection",
    settings_content::ShowWhitespaceSetting::Selection,
    |c| c.project.all_languages.defaults.show_whitespaces
);
vscode_enum_test!(
    vscode_import_render_whitespace_all,
    "editor.renderWhitespace",
    "all",
    settings_content::ShowWhitespaceSetting::All,
    |c| c.project.all_languages.defaults.show_whitespaces
);
vscode_enum_test!(
    vscode_import_render_whitespace_none,
    "editor.renderWhitespace",
    "none",
    settings_content::ShowWhitespaceSetting::None,
    |c| c.project.all_languages.defaults.show_whitespaces
);
vscode_enum_test!(
    vscode_import_word_wrap_on,
    "editor.wordWrap",
    "on",
    settings_content::SoftWrap::EditorWidth,
    |c| c.project.all_languages.defaults.soft_wrap
);
vscode_enum_test!(
    vscode_import_word_wrap_prefer_line,
    "editor.wordWrap",
    "wordWrapColumn",
    settings_content::SoftWrap::PreferLine,
    |c| c.project.all_languages.defaults.soft_wrap
);
vscode_enum_test!(
    vscode_import_word_wrap_bounded,
    "editor.wordWrap",
    "bounded",
    settings_content::SoftWrap::Bounded,
    |c| c.project.all_languages.defaults.soft_wrap
);
vscode_enum_test!(
    vscode_import_word_wrap_off,
    "editor.wordWrap",
    "off",
    settings_content::SoftWrap::None,
    |c| c.project.all_languages.defaults.soft_wrap
);

#[test]
fn vscode_import_tab_size_and_line_length() {
    let imported = parse_vscode(r#"{"editor.tabSize": 7, "editor.wordWrapColumn": 111}"#);
    assert_eq!(
        imported.project.all_languages.defaults.tab_size,
        std::num::NonZeroU32::new(7)
    );
    assert_eq!(
        imported
            .project
            .all_languages
            .defaults
            .preferred_line_length,
        Some(111)
    );
}

#[test]
fn vscode_import_zero_tab_size_is_ignored() {
    let imported = parse_vscode(r#"{"editor.tabSize": 0}"#);
    assert_eq!(imported.project.all_languages.defaults.tab_size, None);
}

#[test]
fn vscode_import_insert_spaces_false_sets_hard_tabs() {
    let imported = parse_vscode(r#"{"editor.insertSpaces": false}"#);
    assert_eq!(
        imported.project.all_languages.defaults.hard_tabs,
        Some(true)
    );
}

#[test]
fn vscode_import_insert_spaces_true_clears_hard_tabs() {
    let imported = parse_vscode(r#"{"editor.insertSpaces": true}"#);
    assert_eq!(
        imported.project.all_languages.defaults.hard_tabs,
        Some(false)
    );
}

#[test]
fn vscode_import_rulers_array_collects_integers() {
    let imported = parse_vscode(r#"{"editor.rulers": [80, 120, "skip"]}"#);
    assert_eq!(
        imported.project.all_languages.defaults.wrap_guides,
        Some(vec![80, 120])
    );
}

#[test]
fn vscode_import_fonts_split_and_trim_quotes() {
    let imported =
        parse_vscode(r#"{"editor.fontFamily": "Cascadia Code, 'Consolas', \"Courier New\""}"#);
    let theme = &imported.theme;
    assert_eq!(
        theme.buffer_font_family.as_ref().map(|f| f.0.as_ref()),
        Some("Cascadia Code")
    );
    let fallbacks: Vec<_> = theme
        .buffer_font_fallbacks
        .as_ref()
        .expect("fallbacks")
        .iter()
        .map(|f| f.0.as_ref())
        .collect();
    assert_eq!(fallbacks, vec!["Consolas", "Courier New"]);
}

#[test]
fn vscode_import_single_font_has_no_fallbacks() {
    let imported = parse_vscode(r#"{"editor.fontFamily": "Menlo"}"#);
    assert_eq!(
        imported
            .theme
            .buffer_font_family
            .as_ref()
            .map(|f| f.0.as_ref()),
        Some("Menlo")
    );
    assert_eq!(imported.theme.buffer_font_fallbacks, None);
}

#[test]
fn vscode_import_empty_font_list_is_ignored() {
    let imported = parse_vscode(r#"{"editor.fontFamily": " , , "}"#);
    assert_eq!(imported.theme.buffer_font_family, None);
    assert_eq!(imported.theme.buffer_font_fallbacks, None);
}

#[test]
fn vscode_import_font_size_and_weight() {
    let imported = parse_vscode(r#"{"editor.fontSize": 15.5, "editor.fontWeight": 600}"#);
    assert_eq!(
        imported.theme.buffer_font_size.as_ref().map(|s| s.0),
        Some(15.5)
    );
    assert_eq!(
        imported.theme.buffer_font_weight.as_ref().map(|w| w.0),
        Some(600.0)
    );
}

#[test]
fn vscode_import_terminal_font_size_and_line_height() {
    let imported = parse_vscode(
        r#"{"terminal.integrated.fontSize": 11.5, "terminal.integrated.lineHeight": 1.4}"#,
    );
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(terminal.font_size.as_ref().map(|s| s.0), Some(11.5));
    match terminal.line_height.as_ref() {
        Some(settings_content::TerminalLineHeight::Custom(height)) => {
            assert!((*height - 1.4).abs() < 0.001);
        }
        other => panic!("expected custom line height, got {other:?}"),
    }
}

#[test]
fn vscode_import_terminal_cursor_block() {
    let imported = parse_vscode(r#"{"terminal.integrated.cursorStyle": "block"}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(
        terminal.cursor_shape,
        Some(settings_content::CursorShapeContent::Block)
    );
}

#[test]
fn vscode_import_terminal_cursor_line() {
    let imported = parse_vscode(r#"{"terminal.integrated.cursorStyle": "line"}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(
        terminal.cursor_shape,
        Some(settings_content::CursorShapeContent::Bar)
    );
}

#[test]
fn vscode_import_terminal_cursor_underline() {
    let imported = parse_vscode(r#"{"terminal.integrated.cursorStyle": "underline"}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(
        terminal.cursor_shape,
        Some(settings_content::CursorShapeContent::Underline)
    );
}

#[test]
fn vscode_import_terminal_blink_true() {
    let imported = parse_vscode(r#"{"terminal.integrated.cursorBlinking": true}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(terminal.blinking, Some(settings_content::TerminalBlink::On));
}

#[test]
fn vscode_import_terminal_blink_false() {
    let imported = parse_vscode(r#"{"terminal.integrated.cursorBlinking": false}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(
        terminal.blinking,
        Some(settings_content::TerminalBlink::Off)
    );
}

#[test]
fn vscode_import_terminal_bell_system() {
    let imported = parse_vscode(r#"{"accessibility.signals.terminalBell": {"sound": "on"}}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(terminal.bell, Some(settings_content::TerminalBell::System));
}

#[test]
fn vscode_import_terminal_bell_off() {
    let imported = parse_vscode(r#"{"accessibility.signals.terminalBell": {"sound": "off"}}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(terminal.bell, Some(settings_content::TerminalBell::Off));
}

#[test]
fn vscode_import_terminal_scrollback() {
    let imported = parse_vscode(r#"{"terminal.integrated.scrollback": 5000}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(terminal.max_scroll_history_lines, Some(5000));
}

#[test]
fn vscode_import_disable_system_path_prompts() {
    let imported = parse_vscode(r#"{"files.simpleDialog.enable": true}"#);
    assert_eq!(imported.workspace.use_system_path_prompts, Some(false));
}

#[test]
fn vscode_import_enable_system_path_prompts() {
    let imported = parse_vscode(r#"{"files.simpleDialog.enable": false}"#);
    assert_eq!(imported.workspace.use_system_path_prompts, Some(true));
}

#[test]
fn vscode_import_close_when_empty_true() {
    let imported = parse_vscode(r#"{"window.closeWhenEmpty": true}"#);
    assert_eq!(
        imported.workspace.when_closing_with_no_tabs,
        Some(settings_content::CloseWindowWhenNoItems::CloseWindow)
    );
}

#[test]
fn vscode_import_close_when_empty_false() {
    let imported = parse_vscode(r#"{"window.closeWhenEmpty": false}"#);
    assert_eq!(
        imported.workspace.when_closing_with_no_tabs,
        Some(settings_content::CloseWindowWhenNoItems::KeepWindowOpen)
    );
}

#[test]
fn vscode_import_max_tabs_enabled() {
    let imported = parse_vscode(
        r#"{"workbench.editor.limit.enabled": true, "workbench.editor.limit.value": 7}"#,
    );
    assert_eq!(imported.workspace.max_tabs, std::num::NonZeroUsize::new(7));
}

#[test]
fn vscode_import_max_tabs_disabled_is_ignored() {
    let imported = parse_vscode(
        r#"{"workbench.editor.limit.enabled": false, "workbench.editor.limit.value": 7}"#,
    );
    assert_eq!(imported.workspace.max_tabs, None);
}

#[test]
fn vscode_import_autosave_delay_uses_value() {
    let imported = parse_vscode(r#"{"files.autoSave": "afterDelay", "files.autoSaveDelay": 2500}"#);
    match imported.workspace.autosave {
        Some(settings_content::AutosaveSetting::AfterDelay { milliseconds }) => {
            assert_eq!(milliseconds.0, 2500);
        }
        other => panic!("expected after delay autosave, got {other:?}"),
    }
}

#[test]
fn vscode_import_autosave_delay_defaults_to_one_second() {
    let imported = parse_vscode(r#"{"files.autoSave": "afterDelay"}"#);
    match imported.workspace.autosave {
        Some(settings_content::AutosaveSetting::AfterDelay { milliseconds }) => {
            assert_eq!(milliseconds.0, 1000);
        }
        other => panic!("expected after delay autosave, got {other:?}"),
    }
}

#[test]
fn vscode_import_file_types_inverts_associations() {
    let imported = parse_vscode(
        r#"{"files.associations": {"*.keymap": "c", "*.h": "c", "*.txt": "plaintext"}}"#,
    );
    let value = serde_json::to_value(imported.project.all_languages.file_types)
        .expect("file types serialize");
    let mut c_patterns: Vec<_> = value["c"]
        .as_array()
        .expect("c patterns")
        .iter()
        .map(|pattern| pattern.as_str().expect("string pattern").to_string())
        .collect();
    c_patterns.sort();
    assert_eq!(c_patterns, vec!["*.h".to_string(), "*.keymap".to_string()]);
    assert_eq!(value["plaintext"], json!(["*.txt"]));
}

#[test]
fn vscode_import_file_types_ignores_non_string_targets() {
    let imported = parse_vscode(r#"{"files.associations": {"*.x": 1}}"#);
    assert_eq!(imported.project.all_languages.file_types, None);
}

#[test]
fn vscode_import_node_binary_package_manager() {
    for manager in ["npm", "yarn", "bun", "pnpm"] {
        let content = format!(r#"{{"npm.packageManager": "{manager}"}}"#);
        let imported = parse_vscode(&content);
        assert_eq!(
            imported.node.as_ref().and_then(|n| n.npm_path.as_deref()),
            Some(manager)
        );
    }
}

#[test]
fn vscode_import_node_binary_unknown_package_manager_ignored() {
    let imported = parse_vscode(r#"{"npm.packageManager": "unknown"}"#);
    assert_eq!(imported.node, None);
}

#[test]
fn vscode_import_semantic_token_rules_font_style_variants() {
    let imported = parse_vscode(
        r##"{
            "editor.semanticTokenColorCustomizations": {
                "rules": {
                    "keyword": {"fontStyle": "bold", "foreground": "#ff0000"},
                    "comment": {"fontStyle": "italic", "strikethrough": true},
                    "string": {"fontStyle": "underline", "background": "#00ff00"}
                }
            }
        }"##,
    );
    let rules = imported
        .global_lsp_settings
        .as_ref()
        .and_then(|s| s.semantic_token_rules.as_ref())
        .expect("semantic token rules");
    let keyword = rules
        .rules
        .iter()
        .find(|rule| rule.token_type.as_deref() == Some("keyword"))
        .expect("keyword rule");
    assert_eq!(
        keyword.font_weight,
        Some(settings_content::SemanticTokenFontWeight::Bold)
    );
    assert_eq!(
        keyword.font_style,
        Some(settings_content::SemanticTokenFontStyle::Normal)
    );
    let comment = rules
        .rules
        .iter()
        .find(|rule| rule.token_type.as_deref() == Some("comment"))
        .expect("comment rule");
    assert_eq!(
        comment.font_style,
        Some(settings_content::SemanticTokenFontStyle::Italic)
    );
    assert!(comment.strikethrough.is_some());
    let string = rules
        .rules
        .iter()
        .find(|rule| rule.token_type.as_deref() == Some("string"))
        .expect("string rule");
    assert!(string.underline.is_some());
    assert!(string.background_color.is_some());
}

#[test]
fn vscode_import_semantic_token_rules_bold_italic() {
    let imported = parse_vscode(
        r#"{
            "editor.semanticTokenColorCustomizations": {
                "rules": {
                    "type": {"fontStyle": "bold italic"}
                }
            }
        }"#,
    );
    let rule = &imported
        .global_lsp_settings
        .as_ref()
        .and_then(|s| s.semantic_token_rules.as_ref())
        .expect("semantic token rules")
        .rules
        .first()
        .expect("rule");
    assert_eq!(
        rule.font_style,
        Some(settings_content::SemanticTokenFontStyle::Italic)
    );
    assert_eq!(
        rule.font_weight,
        Some(settings_content::SemanticTokenFontWeight::Bold)
    );
}

#[test]
fn vscode_import_command_palette_history_zero_disables() {
    let imported = parse_vscode(r#"{"workbench.commandPalette.history": 0}"#);
    assert_eq!(
        imported
            .command_palette
            .as_ref()
            .and_then(|c| c.use_command_history),
        Some(false)
    );
}

#[test]
fn vscode_import_command_palette_history_positive_enables() {
    let imported = parse_vscode(r#"{"workbench.commandPalette.history": 12}"#);
    assert_eq!(
        imported
            .command_palette
            .as_ref()
            .and_then(|c| c.use_command_history),
        Some(true)
    );
}

#[test]
fn vscode_import_reduce_motion_values() {
    for (value, expected) in [
        ("on", settings_content::ReduceMotionMode::On),
        ("off", settings_content::ReduceMotionMode::Off),
        ("auto", settings_content::ReduceMotionMode::System),
    ] {
        let content = format!(r#"{{"workbench.reduceMotion": "{value}"}}"#);
        assert_eq!(parse_vscode(&content).reduce_motion, Some(expected));
    }
}

#[test]
fn vscode_import_reduce_motion_unknown_is_ignored() {
    assert_eq!(
        parse_vscode(r#"{"workbench.reduceMotion": "sometimes"}"#).reduce_motion,
        None
    );
}

#[test]
fn vscode_import_proxy_copied() {
    assert_eq!(
        parse_vscode(r#"{"http.proxy": "http://localhost:8080"}"#)
            .proxy
            .as_deref(),
        Some("http://localhost:8080")
    );
}

#[test]
fn vscode_import_diagnostics_off_when_problems_decorations_disabled() {
    let imported = parse_vscode(r#"{"problems.decorations.enabled": false}"#);
    assert_eq!(
        imported
            .project_panel
            .as_ref()
            .and_then(|p| p.show_diagnostics),
        Some(settings_content::ShowDiagnostics::Off)
    );
}

#[test]
fn vscode_import_diagnostics_on_keeps_default() {
    let imported = parse_vscode(r#"{"problems.decorations.enabled": true}"#);
    assert_eq!(
        imported.project_panel.and_then(|p| p.show_diagnostics),
        None
    );
}

#[test]
fn vscode_import_explorer_decorations_both_disabled_clears_git_and_diagnostics() {
    let imported = parse_vscode(
        r#"{
            "explorer.decorations.badges": false,
            "explorer.decorations.colors": false
        }"#,
    );
    let panel = imported.project_panel.expect("project panel settings");
    assert_eq!(panel.git_status, Some(false));
    assert_eq!(
        panel.show_diagnostics,
        Some(settings_content::ShowDiagnostics::Off)
    );
}

#[test]
fn vscode_import_hover_delay_and_sticky() {
    let imported =
        parse_vscode(r#"{"editor.hover.hidingDelay": 450, "editor.hover.sticky": false}"#);
    assert_eq!(imported.editor.hover_popover_sticky, Some(false));
    assert_eq!(
        imported
            .editor
            .hover_popover_hiding_delay
            .as_ref()
            .map(|d| d.0),
        Some(450)
    );
}

#[test]
fn vscode_import_format_on_save_modes() {
    for (mode, expected) in [
        (
            "modificationsIfAvailable",
            settings_content::FormatOnSave::ModificationsIfAvailable,
        ),
        (
            "modifications",
            settings_content::FormatOnSave::Modifications,
        ),
        ("file", settings_content::FormatOnSave::On),
    ] {
        let content =
            format!(r#"{{"editor.formatOnSave": true, "editor.formatOnSaveMode": "{mode}"}}"#);
        let imported = parse_vscode(&content);
        assert_eq!(
            imported.project.all_languages.defaults.format_on_save,
            Some(expected)
        );
    }
}

#[test]
fn vscode_import_format_on_save_false_disables() {
    let imported = parse_vscode(r#"{"editor.formatOnSave": false}"#);
    assert_eq!(
        imported.project.all_languages.defaults.format_on_save,
        Some(settings_content::FormatOnSave::Off)
    );
}

#[test]
fn vscode_import_font_family_terminal() {
    let imported = parse_vscode(r#"{"terminal.integrated.fontFamily": "JetBrains Mono, Menlo"}"#);
    let terminal = imported.terminal.as_ref().expect("terminal settings");
    assert_eq!(
        terminal.font_family.as_ref().map(|f| f.0.as_ref()),
        Some("JetBrains Mono")
    );
    let fallbacks: Vec<_> = terminal
        .font_fallbacks
        .as_ref()
        .expect("fallbacks")
        .iter()
        .map(|f| f.0.as_ref())
        .collect();
    assert_eq!(fallbacks, vec!["Menlo"]);
}

#[test]
fn vscode_import_terminal_env_filters_variable_substitutions() {
    let content = if cfg!(target_os = "macos") {
        r#"{"terminal.integrated.env.osx": {"KEEP": "value", "DROP": "$HOME/x"}}"#
    } else if cfg!(target_os = "windows") {
        r#"{"terminal.integrated.env.windows": {"KEEP": "value", "DROP": "$HOME/x"}}"#
    } else {
        r#"{"terminal.integrated.env.linux": {"KEEP": "value", "DROP": "$HOME/x"}}"#
    };
    let imported = parse_vscode(content);
    let env = imported
        .terminal
        .as_ref()
        .and_then(|t| t.project.env.as_ref())
        .expect("terminal env");
    assert_eq!(env.get("KEEP"), Some(&"value".to_string()));
    assert_eq!(env.get("DROP"), None);
}

#[test]
fn vscode_import_shell_path_from_platform_exec() {
    let (key, value) = if cfg!(target_os = "macos") {
        ("terminal.integrated.osxExec", "/bin/zsh")
    } else if cfg!(target_os = "windows") {
        ("terminal.integrated.windowsExec", "pwsh.exe")
    } else {
        ("terminal.integrated.linuxExec", "/bin/bash")
    };
    let imported = parse_vscode(&format!(r#"{{"{key}": "{value}"}}"#));
    let shell = imported
        .terminal
        .as_ref()
        .and_then(|t| t.project.shell.as_ref())
        .expect("shell");
    match shell {
        settings_content::Shell::Program(program) => assert_eq!(program, value),
        other => panic!("expected program shell, got {other:?}"),
    }
}

#[test]
fn vscode_import_window_title_variables_translated() {
    let imported = parse_vscode(
        r#"{"window.title": "${rootName} ${activeRepositoryBranchName} ${activeEditorMedium}"}"#,
    );
    assert_eq!(
        imported.workspace.window_title_format.as_deref(),
        Some("${projectName} ${branch} ${relativePath}")
    );
}

#[test]
fn vscode_import_window_title_zed_variables_pass_through() {
    let imported = parse_vscode(r#"{"window.title": "${projectName}${separator}${filePath}"}"#);
    assert_eq!(
        imported.workspace.window_title_format.as_deref(),
        Some("${projectName}${separator}${filePath}")
    );
}

#[test]
fn vscode_import_window_title_whitespace_only_ignored() {
    let imported = parse_vscode(r#"{"window.title": " ${activeFolderShort} "}"#);
    assert_eq!(imported.workspace.window_title_format, None);
}

#[test]
fn vscode_import_window_title_literal_kept() {
    let imported = parse_vscode(r#"{"window.title": "${activeFolderShort} — literal"}"#);
    assert_eq!(
        imported.workspace.window_title_format.as_deref(),
        Some(" — literal")
    );
}

#[test]
fn vscode_import_window_title_separator() {
    let imported = parse_vscode(r#"{"window.titleSeparator": " | "}"#);
    assert_eq!(
        imported.workspace.window_title_separator.as_deref(),
        Some(" | ")
    );
}

#[test]
fn vscode_import_wrapping_indent_values() {
    for (value, expected) in [
        ("none", settings_content::SoftWrapIndent::None),
        ("same", settings_content::SoftWrapIndent::Same),
        ("indent", settings_content::SoftWrapIndent::ExtraOne),
        ("deepIndent", settings_content::SoftWrapIndent::ExtraTwo),
    ] {
        let content = format!(r#"{{"editor.wrappingIndent": "{value}"}}"#);
        assert_eq!(
            parse_vscode(&content)
                .project
                .all_languages
                .defaults
                .soft_wrap_indent,
            Some(expected)
        );
    }
}

#[test]
fn vscode_import_line_ending_values() {
    for (value, expected) in [
        ("\\n", settings_content::LineEndingSetting::PreferLf),
        ("\\r\\n", settings_content::LineEndingSetting::PreferCrlf),
        ("auto", settings_content::LineEndingSetting::Detect),
    ] {
        let content = format!(r#"{{"files.eol": "{value}"}}"#);
        assert_eq!(
            parse_vscode(&content)
                .project
                .all_languages
                .defaults
                .line_ending,
            Some(expected)
        );
    }
}

#[test]
fn vscode_import_auto_surround_variants() {
    for (value, expected) in [
        ("languageDefined", true),
        ("quotes", true),
        ("brackets", true),
        ("never", false),
    ] {
        let content = format!(r#"{{"editor.autoSurround": "{value}"}}"#);
        assert_eq!(
            parse_vscode(&content)
                .project
                .all_languages
                .defaults
                .use_auto_surround,
            Some(expected)
        );
    }
}

#[test]
fn vscode_import_semantic_highlighting_off() {
    let imported = parse_vscode(r#"{"editor.semanticHighlighting.enabled": false}"#);
    assert_eq!(
        imported.project.all_languages.defaults.semantic_tokens,
        Some(settings_content::SemanticTokens::Off)
    );
}

#[test]
fn vscode_import_semantic_highlighting_full() {
    let imported = parse_vscode(r#"{"editor.semanticHighlighting.enabled": true}"#);
    assert_eq!(
        imported.project.all_languages.defaults.semantic_tokens,
        Some(settings_content::SemanticTokens::Full)
    );
}

#[test]
fn vscode_import_active_pane_modifiers() {
    let imported = parse_vscode(
        r#"{
            "accessibility.dimUnfocused.enabled": true,
            "accessibility.dimUnfocused.opacity": 0.4
        }"#,
    );
    let modifiers = imported.workspace.active_pane_modifiers.expect("modifiers");
    assert_eq!(modifiers.inactive_opacity.map(|o| o.0), Some(0.4));
}

#[test]
fn vscode_import_active_pane_modifiers_requires_enabled() {
    let imported = parse_vscode(r#"{"accessibility.dimUnfocused.opacity": 0.4}"#);
    assert_eq!(imported.workspace.active_pane_modifiers, None);
}

#[test]
fn vscode_import_preview_from_code_navigation_and_multibuffer_defaults() {
    let imported = parse_vscode(r#"{"workbench.editor.enablePreview": false}"#);
    let preview = imported.preview_tabs.expect("preview settings");
    assert_eq!(preview.enabled, Some(false));
    assert_eq!(preview.enable_preview_from_file_finder, None);
    assert_eq!(preview.enable_keep_preview_on_code_navigation, None);
}

#[test]
fn vscode_import_tab_bar_single_show_false() {
    let imported = parse_vscode(r#"{"workbench.editor.showTabs": "single"}"#);
    assert_eq!(imported.tab_bar.and_then(|t| t.show), Some(false));
}

#[test]
fn vscode_import_tab_bar_multiple_show_true() {
    let imported = parse_vscode(r#"{"workbench.editor.showTabs": "multiple"}"#);
    assert_eq!(imported.tab_bar.and_then(|t| t.show), Some(true));
}

#[test]
fn vscode_import_tab_bar_hidden_actions() {
    let imported = parse_vscode(r#"{"workbench.editor.editorActionsLocation": "hidden"}"#);
    assert_eq!(
        imported.tab_bar.and_then(|t| t.show_tab_bar_buttons),
        Some(false)
    );
}

#[test]
fn vscode_import_tab_bar_default_actions_location_ignored() {
    let imported = parse_vscode(r#"{"workbench.editor.editorActionsLocation": "default"}"#);
    assert_eq!(imported.tab_bar, None);
}

#[test]
fn settings_store_default_vim_mode_false() {
    let result = parse_json_with_comments::<Value>(&default_settings()).expect("defaults parse");
    assert_eq!(result["vim_mode"], json!(false));
}

#[test]
fn settings_store_default_buffer_font_size() {
    let result = parse_json_with_comments::<Value>(&default_settings()).expect("defaults parse");
    assert_eq!(result["buffer_font_size"].as_f64(), Some(13.0));
}

#[test]
fn settings_store_default_base_keymap() {
    let result = parse_json_with_comments::<Value>(&default_settings()).expect("defaults parse");
    assert_eq!(result["base_keymap"], json!("JetBrains"));
}

#[test]
fn settings_store_default_settings_is_non_empty_object() {
    let result = parse_json_with_comments::<Value>(&default_settings()).expect("defaults parse");
    assert!(result.as_object().is_some_and(|object| !object.is_empty()));
}

#[test]
fn settings_store_default_semantic_token_rules_parse() {
    let result = parse_json_with_comments::<Value>(&default_semantic_token_rules())
        .expect("semantic token rules parse");
    assert!(result.is_array());
}

#[test]
fn settings_store_default_keymap_parses() {
    let keymap = KeymapFile::parse(&default_keymap()).expect("default keymap parses");
    assert!(keymap.sections().count() > 0);
}

#[test]
fn settings_store_initial_user_settings_parse() {
    let result = parse_json_with_comments::<Value>(&initial_user_settings_content())
        .expect("initial user settings parse");
    assert!(result.is_object());
}

#[test]
fn settings_store_initial_project_settings_parse() {
    let result = parse_json_with_comments::<Value>(&initial_project_settings_content())
        .expect("initial local settings parse");
    assert!(result.is_object());
}

#[test]
fn a_keyboard_can_send_every_shipped_key() {
    let mut checked = 0;
    let mut impossible = Vec::new();
    for path in SettingsAssets::iter().filter(|path| path.starts_with("keymaps/")) {
        let content = asset_str::<SettingsAssets>(&path);
        let keymap = KeymapFile::parse(&content).unwrap_or_else(|error| panic!("{path}: {error}"));
        for (keystrokes, _) in keymap.sections().flat_map(|section| section.bindings()) {
            for keystroke in keystrokes.split_whitespace() {
                checked += 1;
                if !Keystroke::parse(keystroke).unwrap().is_sent_by_macos() {
                    impossible.push(format!("{path}: {keystrokes}"));
                }
            }
        }
    }
    assert!(checked > 1000, "only {checked} keys were found");
    assert!(impossible.is_empty(), "{impossible:#?}");
}

#[test]
fn settings_store_initial_keymap_parses() {
    let keymap = KeymapFile::parse(&initial_keymap_content()).expect("initial keymap parses");
    let _ = keymap.sections().count();
}

#[test]
fn settings_store_visual_test_settings_override_fonts() {
    let value = parse_json_with_comments::<Value>(&visual_test_settings()).expect("parses");
    assert_eq!(value["buffer_font_family"], json!("Menlo"));
    assert_eq!(value["theme"], json!(crate::EMPTY_THEME_NAME));
    assert!(value.get("languages").is_none());
}

#[test]
fn settings_store_test_settings_override_format_on_save() {
    let value = parse_json_with_comments::<Value>(test_settings()).expect("parses");
    assert_eq!(value["format_on_save"], json!("on"));
    assert!(value.get("languages").is_none());
}

macro_rules! json_parse_case {
    ($name:ident, $input:expr, $expected:tt) => {
        #[test]
        fn $name() {
            let value: Value = parse_json_with_comments($input).expect("json parses");
            assert_eq!(value, json!($expected));
        }
    };
}

json_parse_case!(json_comments_line_comment, "// leading\n{\"a\": 1}", {"a": 1});
json_parse_case!(json_comments_trailing_line_comment, "{\"a\": 1} // trailing", {"a": 1});
json_parse_case!(json_comments_block_comment, "/* block */ {\"a\": 1}", {"a": 1});
json_parse_case!(json_comments_trailing_comma_object, "{\"a\": 1,}", {"a": 1});
json_parse_case!(json_comments_trailing_comma_array, "[1, 2,]", [1, 2]);
json_parse_case!(json_comments_nested_values, "{\"a\": [1, {\"b\": true,}],}", {"a": [1, {"b": true}]});

#[test]
fn json_parse_comments_rejects_unclosed_object() {
    assert!(parse_json_with_comments::<Value>("{").is_err());
}

#[test]
fn json_parse_comments_rejects_unclosed_comment() {
    assert!(parse_json_with_comments::<Value>("/* unclosed").is_err());
}

#[test]
fn json_parse_comments_accepts_plain_scalars() {
    assert_eq!(
        parse_json_with_comments::<Value>("true").expect("bool parses"),
        json!(true)
    );
    assert_eq!(
        parse_json_with_comments::<Value>("42").expect("number parses"),
        json!(42)
    );
}

#[test]
fn worktree_id_from_usize_roundtrips() {
    let id = WorktreeId::from_usize(17);
    assert_eq!(id.to_usize(), 17);
    assert_eq!(usize::from(id), 17);
}

#[test]
fn worktree_id_from_proto_roundtrips() {
    let id = WorktreeId::from_proto(99);
    assert_eq!(id.to_proto(), 99);
}

#[test]
fn worktree_id_display_formats_number() {
    assert_eq!(WorktreeId::from_usize(42).to_string(), "42");
}

#[test]
fn worktree_id_ordering_follows_number() {
    assert!(WorktreeId::from_usize(1) < WorktreeId::from_usize(2));
    assert_eq!(WorktreeId::from_usize(2), WorktreeId::from_usize(2));
    assert_ne!(WorktreeId::from_usize(1), WorktreeId::from_usize(2));
}

#[derive(Debug, PartialEq)]
struct ExtraVimModeSetting(bool);

impl Settings for ExtraVimModeSetting {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(content.vim_mode.expect("vim_mode has default"))
    }
}

#[derive(Debug, PartialEq)]
struct ExtraClosePositionSetting(settings_content::ClosePosition);

impl Settings for ExtraClosePositionSetting {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(
            content
                .tabs
                .clone()
                .expect("tabs has default")
                .close_position
                .expect("close_position has default"),
        )
    }
}

#[derive(Debug, PartialEq)]
struct ExtraTabSizeSetting(std::num::NonZeroU32);

impl Settings for ExtraTabSizeSetting {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(
            content
                .project
                .all_languages
                .defaults
                .tab_size
                .expect("tab_size has default"),
        )
    }
}

#[derive(Debug, PartialEq)]
struct ExtraLineLengthSetting(u32);

impl Settings for ExtraLineLengthSetting {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(
            content
                .project
                .all_languages
                .defaults
                .preferred_line_length
                .expect("preferred_line_length has default"),
        )
    }
}

#[derive(Debug, PartialEq)]
struct ExtraBaseKeymapSetting(BaseKeymap);

impl Settings for ExtraBaseKeymapSetting {
    fn from_settings(content: &SettingsContent) -> Self {
        Self(content.base_keymap.expect("base_keymap has default").into())
    }
}

#[gpui::test]
fn settings_store_reads_default_vim_mode(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(false)
    );
}

#[gpui::test]
fn settings_store_reads_default_close_position(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraClosePositionSetting>();
    assert_eq!(
        store.get::<ExtraClosePositionSetting>(None),
        &ExtraClosePositionSetting(settings_content::ClosePosition::Right)
    );
}

#[gpui::test]
fn settings_store_reads_default_base_keymap(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraBaseKeymapSetting>();
    assert_eq!(
        store.get::<ExtraBaseKeymapSetting>(None),
        &ExtraBaseKeymapSetting(BaseKeymap::JetBrains)
    );
}

#[gpui::test]
fn settings_store_user_setting_overrides_vim_mode(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(true)
    );
}

#[gpui::test]
fn settings_store_user_setting_overrides_close_position(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraClosePositionSetting>();
    store
        .set_user_settings(r#"{"tabs": {"close_position": "left"}}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraClosePositionSetting>(None),
        &ExtraClosePositionSetting(settings_content::ClosePosition::Left)
    );
}

#[gpui::test]
fn settings_store_user_setting_overrides_line_length(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraLineLengthSetting>();
    store
        .set_user_settings(r#"{"preferred_line_length": 77}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraLineLengthSetting>(None),
        &ExtraLineLengthSetting(77)
    );
}

#[gpui::test]
fn settings_store_user_setting_overrides_tab_size(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraTabSizeSetting>();
    store
        .set_user_settings(r#"{"tab_size": 3}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraTabSizeSetting>(None),
        &ExtraTabSizeSetting(std::num::NonZeroU32::new(3).unwrap())
    );
}

#[gpui::test]
fn settings_store_user_setting_reset_to_default(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("user settings parse");
    store
        .set_user_settings(r#"{}"#, cx)
        .expect("empty settings parse");
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(false)
    );
}

#[gpui::test]
fn settings_store_user_settings_with_comments_parse(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store
        .set_user_settings(
            r#"{
                // enable vim mode
                "vim_mode": true,
            }"#,
            cx,
        )
        .expect("commented settings parse");
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(true)
    );
}

#[gpui::test]
fn settings_store_invalid_user_json_is_error(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    assert!(store.set_user_settings("{", cx).result().is_err());
}

#[gpui::test]
fn settings_store_invalid_setting_type_is_error(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    assert!(
        store
            .set_user_settings(r#"{"vim_mode": "not a bool"}"#, cx)
            .result()
            .is_err()
    );
}

#[gpui::test]
fn settings_store_global_overrides_default(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store
        .set_global_settings(r#"{"vim_mode": true}"#, cx)
        .expect("global settings parse");
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(true)
    );
}

#[gpui::test]
fn settings_store_user_overrides_global(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store
        .set_global_settings(r#"{"vim_mode": true}"#, cx)
        .expect("global settings parse");
    store
        .set_user_settings(r#"{"vim_mode": false}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(false)
    );
}

#[gpui::test]
fn settings_store_global_settings_merge_with_user(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraVimModeSetting>();
    store.register_setting::<ExtraClosePositionSetting>();
    store
        .set_global_settings(
            r#"{"tabs": {"close_position": "right"}, "vim_mode": true}"#,
            cx,
        )
        .expect("global settings parse");
    store
        .set_user_settings(r#"{"tabs": {"close_position": "left"}}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store.get::<ExtraClosePositionSetting>(None),
        &ExtraClosePositionSetting(settings_content::ClosePosition::Left)
    );
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(true)
    );
}

#[gpui::test]
fn settings_store_local_settings_inherit_from_ancestor(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraLineLengthSetting>();
    let worktree_id = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(util::rel_path::rel_path("root").into()),
            crate::LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 90}"#),
            cx,
        )
        .expect("root local settings parse");
    store
        .set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(util::rel_path::rel_path("root/sub").into()),
            crate::LocalSettingsKind::Settings,
            Some(r#"{}"#),
            cx,
        )
        .expect("child local settings parse");
    let location = crate::SettingsLocation {
        worktree_id,
        path: util::rel_path::rel_path("root/sub/file.rs"),
    };
    assert_eq!(
        store.get::<ExtraLineLengthSetting>(Some(location)),
        &ExtraLineLengthSetting(90)
    );
}

#[gpui::test]
fn settings_store_local_settings_override_user(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store.register_setting::<ExtraLineLengthSetting>();
    store
        .set_user_settings(r#"{"preferred_line_length": 100}"#, cx)
        .expect("user settings parse");
    let worktree_id = WorktreeId::from_usize(1);
    store
        .set_local_settings(
            worktree_id,
            LocalSettingsPath::InWorktree(util::rel_path::rel_path("root").into()),
            crate::LocalSettingsKind::Settings,
            Some(r#"{"preferred_line_length": 80}"#),
            cx,
        )
        .expect("local settings parse");
    let location = crate::SettingsLocation {
        worktree_id,
        path: util::rel_path::rel_path("root/file.rs"),
    };
    assert_eq!(
        store.get::<ExtraLineLengthSetting>(Some(location)),
        &ExtraLineLengthSetting(80)
    );
}

#[gpui::test]
fn settings_store_edits_for_update_changes_vim_mode(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &test_settings());
    store.register_setting::<ExtraVimModeSetting>();
    let old = r#"{
        "vim_mode": false
    }"#;
    let edits = store
        .edits_for_update(old, |content| content.vim_mode = Some(true))
        .expect("edits computed");
    let mut updated = old.to_string();
    for (range, replacement) in edits.into_iter() {
        updated.replace_range(range, &replacement);
    }
    let value: Value = serde_json::from_str(&updated).expect("updated json");
    assert_eq!(value["vim_mode"], json!(true));
}

#[gpui::test]
fn settings_store_edits_for_update_preserves_unknown_keys(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &test_settings());
    store.register_setting::<ExtraVimModeSetting>();
    let old = r#"{
        "custom_key": "keep",
        "vim_mode": false
    }"#;
    let edits = store
        .edits_for_update(old, |content| content.vim_mode = Some(true))
        .expect("edits computed");
    let mut updated = old.to_string();
    for (range, replacement) in edits.into_iter() {
        updated.replace_range(range, &replacement);
    }
    let value: Value = serde_json::from_str(&updated).expect("updated json");
    assert_eq!(value["custom_key"], json!("keep"));
    assert_eq!(value["vim_mode"], json!(true));
}

#[gpui::test]
fn settings_store_ignores_removed_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &default_settings());
    store
        .set_user_settings("{}", cx)
        .result()
        .expect("empty user settings parse");
    let without_removed_settings = store.merged_settings().clone();

    let result = store.set_user_settings(
        r#"{
            "glass": { "tint": 80, "native": true, "blur_radius": 4, "refraction": 12 },
            "islands": {
                "enabled": false,
                "gap": 16,
                "corner_radius": 24,
                "dim_inactive_window": false
            },
            "tool_window_bars": { "show": false, "icon_size": 32, "icon_style": "zed" },
            "tool_window_headers": { "show": false },
            "title_bar": { "show_project_gradient": true },
            "active_pane_modifiers": { "border_size": 4.0 },
            "resize_all_panels_in_dock": ["bottom"],
            "project_panel": { "rounded_selection": false }
        }"#,
        cx,
    );

    assert_eq!(result.parse_status, ParseStatus::Success);
    assert_eq!(result.migration_status, MigrationStatus::NotNeeded);
    assert_eq!(store.merged_settings(), &without_removed_settings);
}

#[gpui::test]
fn settings_store_edits_for_update_rejects_invalid_json(cx: &mut App) {
    let store = SettingsStore::new(cx, &test_settings());
    assert!(store.edits_for_update("{ nope", |_| {}).is_err());
}

#[gpui::test]
fn settings_store_new_text_for_update_adds_nested_key(cx: &mut App) {
    let store = SettingsStore::new(cx, &test_settings());
    let updated = store
        .new_text_for_update("{}".to_string(), |content| {
            content.title_bar.get_or_insert_default().show_branch_name = Some(true);
        })
        .expect("updated text");
    let value: Value = serde_json::from_str(&updated).expect("valid json");
    assert_eq!(value["title_bar"]["show_branch_name"], json!(true));
}

#[gpui::test]
fn settings_store_new_text_for_update_rejects_invalid_json(cx: &mut App) {
    let store = SettingsStore::new(cx, &test_settings());
    assert!(
        store
            .new_text_for_update("{ nope".to_string(), |_| {})
            .is_err()
    );
}

#[gpui::test]
fn settings_store_get_merged_settings_exposes_user_values(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &test_settings());
    store
        .set_user_settings(r#"{"preferred_line_length": 66}"#, cx)
        .expect("user settings parse");
    assert_eq!(
        store
            .merged_settings()
            .project
            .all_languages
            .defaults
            .preferred_line_length,
        Some(66)
    );
}

#[gpui::test]
fn settings_store_setting_registered_after_user_settings(cx: &mut App) {
    let mut store = SettingsStore::new(cx, &test_settings());
    store
        .set_user_settings(r#"{"vim_mode": true}"#, cx)
        .expect("user settings parse");
    store.register_setting::<ExtraVimModeSetting>();
    assert_eq!(
        store.get::<ExtraVimModeSetting>(None),
        &ExtraVimModeSetting(true)
    );
}
