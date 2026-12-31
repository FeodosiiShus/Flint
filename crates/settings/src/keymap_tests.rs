use collections::HashMap;
use gpui::{App, DummyKeyboardMapper, KeybindingKeystroke, Keystroke};
use settings_content::BaseKeymapContent;
use util::asset_str;

use crate::{
    BaseKeymap, KeybindSource, KeybindUpdateOperation, KeybindUpdateTarget, KeymapFile,
    KeymapFileLoadResult, Settings, SettingsAssets, SettingsContent,
};

gpui::actions!(keymap_tests, [SimpleAction, OtherAction]);

#[test]
fn keymap_files_without_bindings_are_accepted() {
    for (content, sections) in [
        ("", 0),
        ("  \n\t  ", 0),
        ("[]", 0),
        (r#"[{"context": "Editor"}]"#, 1),
    ] {
        let keymap = KeymapFile::parse(content).expect(content);
        assert_eq!(keymap.sections().count(), sections, "{content:?}");
    }
}

#[test]
fn files_that_are_not_a_list_of_sections_are_rejected() {
    for content in [
        "[{",
        r#"{"bindings": {}}"#,
        r#""bindings""#,
        r#"[["a", "b"]]"#,
    ] {
        assert!(KeymapFile::parse(content).is_err(), "{content}");
    }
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

#[gpui::test]
fn a_broken_binding_is_reported_with_its_reason(cx: &mut App) {
    for (keymap, expected) in [
        (
            r#"[{"context": "Editor &&", "bindings": {"a": "keymap_tests::SimpleAction"}}]"#,
            "Parse error in section `context` field",
        ),
        (
            r#"[{"bindings": {"a": "keymap_tests::Missing"}}]"#,
            "didn't find an action named",
        ),
        (
            r#"[{"bindings": {"ctrl-a-b": "keymap_tests::SimpleAction"}}]"#,
            "invalid keystroke",
        ),
        (
            r#"[{"bindings": {"a": "keymap_tests::SimpleAction"}, "mystery": 1}]"#,
            "Unrecognized fields",
        ),
        (
            r#"[{"bindings": {"a": ["keymap_tests::SimpleAction"]}}]"#,
            "expected two-element array",
        ),
        (r#"[{"bindings": {"a": []}}]"#, "expected two-element array"),
        (
            r#"[{"bindings": {"a": ["keymap_tests::SimpleAction", {}, null, "лишний 🎉"]}}]"#,
            "expected two-element array",
        ),
        (
            r#"[{"bindings": {"a": [42, null]}}]"#,
            "first element is not a string",
        ),
        (
            r#"[{"bindings": {"a": ["ключ🎉", 42]}}]"#,
            "didn't find an action named",
        ),
        (
            r#"[{"unbind": {"a": null}}]"#,
            "expected action name string or [name, input] array.",
        ),
        (
            r#"[{"unbind": {"a": ["zed::Unbind", "keymap_tests::SimpleAction"]}}]"#,
            "as an unbind target",
        ),
    ] {
        let KeymapFileLoadResult::SomeFailedToLoad { error_message, .. } =
            KeymapFile::load(keymap, cx)
        else {
            panic!("expected a partial load failure for {keymap}");
        };
        assert!(
            error_message.0.contains(expected),
            "{keymap}: {:?} should contain {expected:?}",
            error_message.0
        );
    }
}

#[gpui::test]
fn keymap_load_two_element_action_array(cx: &mut App) {
    let result = KeymapFile::load(
        r#"[{"bindings": {"ctrl-k": ["keymap_tests::SimpleAction", {"text": "пример 🎉"}]}}]"#,
        cx,
    );
    let KeymapFileLoadResult::Success { key_bindings } = result else {
        panic!("valid two-element action should load: {result:?}");
    };
    assert_eq!(key_bindings.len(), 1);
    assert_eq!(
        key_bindings[0].action().name(),
        "keymap_tests::SimpleAction"
    );
    assert_eq!(
        key_bindings[0].action_input().as_deref(),
        Some("{\"text\":\"пример 🎉\"}")
    );
}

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
        r#"[{"context": "Editor", "bindings": {"ctrl-s": "keymap_tests::SimpleAction"}}]"#,
        cx,
    );
    match result {
        KeymapFileLoadResult::Success { key_bindings } => {
            assert_eq!(key_bindings.len(), 1);
            assert_eq!(
                key_bindings[0].action().name(),
                "keymap_tests::SimpleAction"
            );
        }
        other => panic!("expected success, got {other:?}"),
    }
}

#[gpui::test]
fn keymap_load_partial_failure_keeps_valid_bindings(cx: &mut App) {
    let result = KeymapFile::load(
        r#"[{"bindings": {"ctrl-s": "keymap_tests::SimpleAction", "bad-key": "keymap_tests::Missing"}}]"#,
        cx,
    );
    match result {
        KeymapFileLoadResult::SomeFailedToLoad { key_bindings, .. } => {
            assert_eq!(key_bindings.len(), 1);
            assert_eq!(
                key_bindings[0].action().name(),
                "keymap_tests::SimpleAction"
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
fn every_base_keymap_can_be_chosen_by_its_name() {
    assert_eq!(BaseKeymap::names().count(), BaseKeymap::OPTIONS.len());
    for (name, keymap) in BaseKeymap::OPTIONS {
        assert_eq!(BaseKeymap::from_names(name), keymap, "{name}");
        let content: BaseKeymapContent = keymap.into();
        assert_eq!(BaseKeymap::from(content), keymap, "{name}");
        if let Some(path) = keymap.asset_path() {
            assert!(SettingsAssets::get(path).is_some(), "{path} is not shipped");
        }
    }
    for unknown in ["", "Not A Keymap"] {
        assert_eq!(
            BaseKeymap::from_names(unknown),
            BaseKeymap::Zed,
            "{unknown:?}"
        );
    }
}

#[test]
fn base_keymap_setting_reads_content() {
    let content: SettingsContent =
        serde_json::from_str(r#"{"base_keymap": "JetBrains"}"#).expect("valid settings");
    assert_eq!(BaseKeymap::from_settings(&content), BaseKeymap::JetBrains);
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
