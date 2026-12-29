use crate::merge_from::MergeFrom;
use crate::*;
use collections::{BTreeMap, BTreeSet, HashMap, HashSet, IndexMap};
use serde_json::json;
use std::num::NonZeroU32;
use std::sync::Arc;

#[test]
fn merge_vec_overwrites_instead_of_extending() {
    let mut left = vec![1, 2, 3];
    left.merge_from(&vec![4]);
    assert_eq!(left, vec![4]);
}

#[test]
fn merge_option_none_is_ignored() {
    let mut left = Some(5);
    left.merge_from(&None);
    assert_eq!(left, Some(5));
}

#[test]
fn merge_option_none_takes_some() {
    let mut left: Option<String> = None;
    left.merge_from(&Some("value".into()));
    assert_eq!(left.as_deref(), Some("value"));
}

#[test]
fn merge_option_some_merges_inner_value() {
    let mut left = Some(vec![1, 2]);
    left.merge_from(&Some(vec![3]));
    assert_eq!(left, Some(vec![3]));
}

#[test]
fn merge_option_some_with_none_keeps_left() {
    let mut left: Option<u32> = Some(1);
    left.merge_from_option(None);
    assert_eq!(left, Some(1));
}

#[test]
fn merge_option_some_with_some_updates() {
    let mut left = Some(1);
    left.merge_from_option(Some(&Some(2)));
    assert_eq!(left, Some(2));
}

#[test]
fn merge_box_recurses() {
    let mut left = Box::new(vec![1, 2]);
    left.merge_from(&Box::new(vec![3]));
    assert_eq!(*left, vec![3]);
}

#[test]
fn merge_hash_map_recurses_and_adds_keys() {
    let mut left = HashMap::default();
    left.insert("keep".to_string(), 1);
    left.insert("replace".to_string(), 2);
    let mut right = HashMap::default();
    right.insert("replace".to_string(), 3);
    right.insert("added".to_string(), 4);
    left.merge_from(&right);
    assert_eq!(left.get("keep"), Some(&1));
    assert_eq!(left.get("replace"), Some(&3));
    assert_eq!(left.get("added"), Some(&4));
}

#[test]
fn merge_btree_map_recurses_and_preserves_order() {
    let mut left = BTreeMap::new();
    left.insert("b".to_string(), 1);
    left.insert("a".to_string(), 2);
    let mut right = BTreeMap::new();
    right.insert("c".to_string(), 3);
    right.insert("a".to_string(), 4);
    left.merge_from(&right);
    assert_eq!(
        left.into_iter().collect::<Vec<_>>(),
        vec![
            ("a".to_string(), 4),
            ("b".to_string(), 1),
            ("c".to_string(), 3)
        ]
    );
}

#[test]
fn merge_index_map_merges_values_and_keeps_key_order() {
    let mut left = IndexMap::default();
    left.insert("first".to_string(), 1);
    left.insert("second".to_string(), 2);
    let mut right = IndexMap::default();
    right.insert("second".to_string(), 20);
    right.insert("third".to_string(), 3);
    left.merge_from(&right);
    assert_eq!(
        left.keys().map(String::as_str).collect::<Vec<_>>(),
        vec!["first", "second", "third"]
    );
    assert_eq!(left.get("second"), Some(&20));
}

#[test]
fn merge_btree_set_is_union() {
    let mut left = BTreeSet::from(["a", "b"]);
    left.merge_from(&BTreeSet::from(["b", "c"]));
    assert_eq!(left.into_iter().collect::<Vec<_>>(), vec!["a", "b", "c"]);
}

#[test]
fn merge_hash_set_is_union() {
    let mut left = HashSet::default();
    left.insert("a");
    let mut right = HashSet::default();
    right.insert("b");
    right.insert("a");
    left.merge_from(&right);
    assert_eq!(left.len(), 2);
    assert!(left.contains("a"));
    assert!(left.contains("b"));
}

#[test]
fn merge_json_value_objects_deeply() {
    let mut left = json!({ "a": { "x": 1, "y": 2 }, "b": [1, 2], "c": 1, "d": true });
    let right = json!({ "a": { "y": 20, "z": 3 }, "b": [9], "c": 2, "e": null });
    left.merge_from(&right);
    assert_eq!(
        left,
        json!({ "a": { "x": 1, "y": 20, "z": 3 }, "b": [9], "c": 2, "d": true, "e": null })
    );
}

#[test]
fn merge_json_value_replaces_whole_value_for_arrays_and_scalars() {
    let mut left = json!([1, 2, 3]);
    left.merge_from(&json!([4]));
    assert_eq!(left, json!([4]));
    let mut left = json!({ "a": 1 });
    left.merge_from(&json!(null));
    assert_eq!(left, json!(null));
}

#[test]
fn extending_vec_appends_in_order() {
    let mut vec = ExtendingVec::from(vec![1, 2]);
    vec.merge_from(&ExtendingVec::from(vec![2, 3]));
    assert_eq!(vec.0, vec![1, 2, 2, 3]);
}

#[test]
fn splicing_vec_without_marker_replaces_inherited_list() {
    let mut value = SplicingVec::from(vec!["a".into(), "b".into()]);
    value.merge_from(&SplicingVec::from(vec!["c".into()]));
    assert_eq!(value.0, vec!["c"]);
}

#[test]
fn splicing_vec_marker_expands_inherited_list() {
    let mut value = SplicingVec::from(vec!["a".into(), "b".into()]);
    value.merge_from(&SplicingVec::from(vec![
        "x".into(),
        SplicingVec::REST.into(),
        "y".into(),
    ]));
    assert_eq!(value.0, vec!["x", "a", "b", "y"]);
}

#[test]
fn splicing_vec_deduplicates_keeping_earlier_position() {
    let mut value = SplicingVec::from(vec!["a".into(), "b".into()]);
    value.merge_from(&SplicingVec::from(vec![
        "b".into(),
        SplicingVec::REST.into(),
        "a".into(),
        "a".into(),
    ]));
    assert_eq!(value.0, vec!["b", "a"]);
}

#[test]
fn splicing_vec_multiple_markers_expand_each_time_but_deduplicate() {
    let mut value = SplicingVec::from(vec!["a".into(), "b".into()]);
    value.merge_from(&SplicingVec::from(vec![
        SplicingVec::REST.into(),
        "c".into(),
        SplicingVec::REST.into(),
    ]));
    assert_eq!(value.0, vec!["a", "b", "c"]);
}

#[test]
fn splicing_vec_empty_other_clears_value() {
    let mut value = SplicingVec::from(vec!["a".into()]);
    value.merge_from(&SplicingVec::default());
    assert!(value.0.is_empty());
}

#[test]
fn splicing_vec_marker_with_empty_inherited_value_yields_empty() {
    let mut value = SplicingVec::default();
    value.merge_from(&SplicingVec::from(vec![SplicingVec::REST.into()]));
    assert!(value.0.is_empty());
}

#[test]
fn extending_set_deduplicates_and_preserves_order() {
    let mut set = ExtendingSet::from(vec!["b", "a", "b"]);
    assert_eq!(set.0.iter().copied().collect::<Vec<_>>(), vec!["b", "a"]);
    set.merge_from(&ExtendingSet::from(vec!["a", "c"]));
    assert_eq!(
        set.0.iter().copied().collect::<Vec<_>>(),
        vec!["b", "a", "c"]
    );
}

#[test]
fn extending_set_merge_is_idempotent() {
    let other = ExtendingSet::from(vec!["x", "y"]);
    let mut set = ExtendingSet::from(vec!["z"]);
    set.merge_from(&other);
    let once = set.clone();
    set.merge_from(&other);
    assert_eq!(set, once);
}

#[test]
fn path_hyperlink_regexes_expands_rest_and_dedupes_joined_lines() {
    let mut value: PathHyperlinkRegexes = serde_json::from_value(json!(["...", ["..."]])).unwrap();
    value.merge_from(&serde_json::from_value(json!([["a", "b"], "...", "a\nb", "..."])).unwrap());
    assert_eq!(value.0.len(), 3);
    assert_eq!(
        value.0[0],
        PathHyperlinkRegex::MultiLine(vec!["a".into(), "b".into()])
    );
    assert_eq!(value.0[1], PathHyperlinkRegex::SingleLine("...".into()));
    assert_eq!(
        value.0[2],
        PathHyperlinkRegex::MultiLine(vec!["...".into()])
    );
}

#[test]
fn path_hyperlink_regexes_empty_other_clears() {
    let mut value: PathHyperlinkRegexes = serde_json::from_value(json!(["a"])).unwrap();
    value.merge_from(&PathHyperlinkRegexes::default());
    assert!(value.0.is_empty());
}

#[test]
fn semantic_token_rules_merge_prepends_other_rules() {
    let mut value: SemanticTokenRules = serde_json::from_value(json!([
        { "token_type": "keyword", "style": ["bold"] }
    ]))
    .unwrap();
    let other: SemanticTokenRules = serde_json::from_value(json!([
        { "token_type": "string" },
        { "token_type": "comment", "font_style": "italic" }
    ]))
    .unwrap();
    value.merge_from(&other);
    let types = value
        .rules
        .iter()
        .filter_map(|rule| rule.token_type.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(types, vec!["string", "comment", "keyword"]);
}

#[test]
fn all_languages_merge_keeps_existing_language_servers_pure() {
    let mut base = AllLanguageSettingsContent::default();
    base.languages.0.insert(
        "Rust".into(),
        LanguageSettingsContent {
            language_servers: Some(vec![ConfiguredLanguageServer::new("rust-analyzer")]),
            tab_size: NonZeroU32::new(4),
            ..Default::default()
        },
    );
    let mut other = AllLanguageSettingsContent::default();
    other.defaults.tab_size = NonZeroU32::new(2);
    other.defaults.language_servers = Some(vec![ConfiguredLanguageServer::new("other")]);
    other.languages.0.insert(
        "Rust".into(),
        LanguageSettingsContent {
            language_servers: Some(vec![ConfiguredLanguageServer::new("rust-analyzer")]),
            hard_tabs: Some(true),
            ..Default::default()
        },
    );
    base.merge_from(&other);
    let rust = base.languages.0.get("Rust").unwrap();
    assert_eq!(
        rust.language_servers,
        Some(vec![ConfiguredLanguageServer::new("rust-analyzer")])
    );
    assert_eq!(rust.tab_size, NonZeroU32::new(2));
    assert_eq!(rust.hard_tabs, Some(true));
    assert_eq!(
        base.defaults.language_servers,
        Some(vec![ConfiguredLanguageServer::new("other")])
    );
}

#[test]
fn all_languages_merge_new_language_inherits_defaults_without_language_servers() {
    let mut base = AllLanguageSettingsContent::default();
    base.defaults.tab_size = NonZeroU32::new(4);
    base.defaults.language_servers = Some(vec![ConfiguredLanguageServer::new("default-server")]);
    let mut other = AllLanguageSettingsContent::default();
    other.defaults.tab_size = NonZeroU32::new(8);
    other.defaults.language_servers = Some(vec![ConfiguredLanguageServer::new("ignored")]);
    other.languages.0.insert(
        "Python".into(),
        LanguageSettingsContent {
            language_servers: Some(vec![ConfiguredLanguageServer::new("pyright")]),
            ..Default::default()
        },
    );
    base.merge_from(&other);
    let python = base.languages.0.get("Python").unwrap();
    assert_eq!(python.tab_size, NonZeroU32::new(8));
    assert_eq!(
        python.language_servers,
        Some(vec![ConfiguredLanguageServer::new("pyright")])
    );
}

#[test]
fn all_languages_merge_unions_file_types() {
    let mut base = AllLanguageSettingsContent::default();
    base.file_types = Some(FileTypeMap(HashMap::default()));
    base.file_types.as_mut().unwrap().0.insert(
        Arc::from("Rust"),
        ExtendingSet::from(vec!["rs".to_string()]),
    );
    let mut other = AllLanguageSettingsContent::default();
    other.file_types = Some(FileTypeMap(HashMap::default()));
    other.file_types.as_mut().unwrap().0.insert(
        Arc::from("Rust"),
        ExtendingSet::from(vec!["rs".to_string(), "rlib".to_string()]),
    );
    other.file_types.as_mut().unwrap().0.insert(
        Arc::from("TOML"),
        ExtendingSet::from(vec!["toml".to_string()]),
    );
    base.merge_from(&other);
    let file_types = base.file_types.unwrap();
    assert_eq!(
        file_types.0[&Arc::from("Rust")]
            .0
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["rs", "rlib"]
    );
    assert_eq!(file_types.0[&Arc::from("TOML")].0.len(), 1);
}

#[test]
fn worktree_settings_merge_splices_hidden_files_and_extending_private_files() {
    let mut base = WorktreeSettingsContent::default();
    base.hidden_files = Some(SplicingVec::from(vec!["**/.*".into()]));
    base.private_files = Some(ExtendingVec::from(vec!["*.env".to_string()]));
    let mut other = WorktreeSettingsContent::default();
    other.hidden_files = Some(SplicingVec::from(vec!["**/*.log".into(), "...".into()]));
    other.private_files = Some(ExtendingVec::from(vec!["*.pem".to_string()]));
    base.merge_from(&other);
    assert_eq!(base.hidden_files.unwrap().0, vec!["**/*.log", "**/.*"]);
    assert_eq!(base.private_files.unwrap().0, vec!["*.env", "*.pem"]);
}

#[test]
fn theme_style_content_merge_deeply_merges_colors_and_syntax() {
    let mut base: ThemeStyleContent = serde_json::from_value(json!({
        "background": "#000000",
        "border": "#111111",
        "conflict": "#aa0000",
        "syntax": { "keyword": { "color": "#ff00ff" } }
    }))
    .unwrap();
    let other: ThemeStyleContent = serde_json::from_value(json!({
        "background": "#222222",
        "syntax": { "string": { "color": "#00ff00" } }
    }))
    .unwrap();
    base.merge_from(&other);
    assert_eq!(base.colors.background, Some(ThemeColor::from("#222222")));
    assert_eq!(base.colors.border, Some(ThemeColor::from("#111111")));
    assert_eq!(base.status.conflict, Some(ThemeColor::from("#aa0000")));
    assert_eq!(
        base.syntax.get("keyword").unwrap().color,
        Some(ThemeColor::from("#ff00ff"))
    );
    assert_eq!(
        base.syntax.get("string").unwrap().color,
        Some(ThemeColor::from("#00ff00"))
    );
}

#[test]
fn theme_selection_merge_replaces_whole_untagged_value() {
    let mut left = ThemeSelection::Static(ThemeName(Arc::from("One Dark")));
    left.merge_from(&ThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::Light,
        light: ThemeName(Arc::from("One Light")),
        dark: ThemeName(Arc::from("One Dark")),
    });
    assert!(matches!(
        left,
        ThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Light,
            ..
        }
    ));
}

#[test]
fn settings_content_merge_preserves_unset_fields_and_overrides_set_fields() {
    let mut base: SettingsContent = serde_json::from_value(json!({
        "hide_mouse": "never",
        "vim_mode": true,
        "ui_font_size": 14,
        "buffer_font_size": 12,
        "terminal": { "shell": { "program": "bash" }, "font_size": 11 }
    }))
    .unwrap();
    let other: SettingsContent = serde_json::from_value(json!({
        "vim_mode": false,
        "ui_font_size": 16,
        "terminal": { "font_size": 13 }
    }))
    .unwrap();
    base.merge_from(&other);
    assert_eq!(base.hide_mouse, Some(HideMouseMode::Never));
    assert_eq!(base.vim_mode, Some(false));
    assert_eq!(base.theme.ui_font_size, Some(FontSize(16.0)));
    assert_eq!(base.theme.buffer_font_size, Some(FontSize(12.0)));
    let terminal = base.terminal.unwrap();
    assert_eq!(terminal.project.shell, Some(Shell::Program("bash".into())));
    assert_eq!(terminal.font_size, Some(FontSize(13.0)));
}
