use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;
use std::sync::Arc;

use collections::{BTreeMap, BTreeSet, HashMap, HashSet, IndexMap};
use serde_json::json;

use crate::merge_from::MergeFrom;
use crate::*;

macro_rules! overwrite_merge_case {
    ($name:ident, $ty:ty, $left:expr, $right:expr) => {
        #[test]
        fn $name() {
            let mut value: $ty = $left;
            value.merge_from(&$right);
            assert_eq!(value, $right);
        }
    };
}

overwrite_merge_case!(merge_overwrites_u16, u16, 1, 2);
overwrite_merge_case!(merge_overwrites_u32, u32, 1, 2);
overwrite_merge_case!(merge_overwrites_u64, u64, 1, 2);
overwrite_merge_case!(merge_overwrites_usize, usize, 1, 2);
overwrite_merge_case!(merge_overwrites_i16, i16, -1, 2);
overwrite_merge_case!(merge_overwrites_i32, i32, -1, 2);
overwrite_merge_case!(merge_overwrites_i64, i64, -1, 2);
overwrite_merge_case!(merge_overwrites_bool, bool, false, true);
overwrite_merge_case!(merge_overwrites_f32, f32, 1.0, 2.5);
overwrite_merge_case!(merge_overwrites_f64, f64, 1.0, 2.5);
overwrite_merge_case!(merge_overwrites_char, char, 'a', 'b');
overwrite_merge_case!(
    merge_overwrites_string,
    String,
    String::from("old"),
    String::from("new")
);
overwrite_merge_case!(
    merge_overwrites_arc_str,
    Arc<str>,
    Arc::from("old"),
    Arc::from("new")
);
overwrite_merge_case!(
    merge_overwrites_path_buf,
    PathBuf,
    PathBuf::from("old"),
    PathBuf::from("new")
);

#[test]
fn merge_overwrites_nonzero_values() {
    let mut value = NonZeroUsize::new(1).unwrap();
    value.merge_from(&NonZeroUsize::new(9).unwrap());
    assert_eq!(value.get(), 9);
    let mut value = NonZeroU32::new(2).unwrap();
    value.merge_from(&NonZeroU32::new(7).unwrap());
    assert_eq!(value.get(), 7);
}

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
fn extending_vec_converts_from_and_into_vec() {
    let converted: Vec<u32> = ExtendingVec::from(vec![1, 2, 3]).into();
    assert_eq!(converted, vec![1, 2, 3]);
}

#[test]
fn extending_vec_serde_roundtrip() {
    let value: ExtendingVec<String> = serde_json::from_value(json!(["a", "b"])).unwrap();
    assert_eq!(value.0, vec!["a", "b"]);
    assert_eq!(serde_json::to_value(&value).unwrap(), json!(["a", "b"]));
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
fn splicing_vec_serde_roundtrip() {
    let value: SplicingVec = serde_json::from_value(json!(["a", "...", "b"])).unwrap();
    assert_eq!(value.0, vec!["a", "...", "b"]);
    assert_eq!(
        serde_json::to_value(&value).unwrap(),
        json!(["a", "...", "b"])
    );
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
fn extending_set_serde_roundtrip() {
    let value: ExtendingSet<String> = serde_json::from_value(json!(["a", "b", "a"])).unwrap();
    assert_eq!(
        value.0.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    assert_eq!(serde_json::to_value(&value).unwrap(), json!(["a", "b"]));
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
fn semantic_token_rule_no_style_defined_checks_every_field() {
    assert!(SemanticTokenRule::default().no_style_defined());
    assert!(
        !SemanticTokenRule {
            style: vec!["bold".into()],
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            foreground_color: Some(gpui::Rgba {
                r: 1.,
                g: 0.,
                b: 0.,
                a: 1.
            }),
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            background_color: Some(gpui::Rgba {
                r: 1.,
                g: 0.,
                b: 0.,
                a: 1.
            }),
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            underline: Some(SemanticTokenColorOverride::InheritForeground(true)),
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            strikethrough: Some(SemanticTokenColorOverride::InheritForeground(true)),
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            font_weight: Some(SemanticTokenFontWeight::Bold),
            ..Default::default()
        }
        .no_style_defined()
    );
    assert!(
        !SemanticTokenRule {
            font_style: Some(SemanticTokenFontStyle::Italic),
            ..Default::default()
        }
        .no_style_defined()
    );
}

#[test]
fn semantic_token_rules_parse_json_lenient_and_reject_unknown_fields() {
    let parsed = SemanticTokenRules::parse("[{\"token_type\":\"fn\",},]").unwrap();
    assert_eq!(parsed.rules.len(), 1);
    assert_eq!(parsed.rules[0].token_type.as_deref(), Some("fn"));
    assert!(SemanticTokenRules::parse("not json").is_err());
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
fn extension_capability_process_exec_serde() {
    let value = ExtensionCapabilityContent::ProcessExec {
        command: "git".into(),
        args: vec!["status".into(), "*".into()],
    };
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(
        encoded,
        json!({ "kind": "process:exec", "command": "git", "args": ["status", "*"] })
    );
    let parsed: ExtensionCapabilityContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(parsed, value);
}

#[test]
fn extension_capability_download_file_serde() {
    let value = ExtensionCapabilityContent::DownloadFile {
        host: "example.com".into(),
        path: vec!["a".into()],
    };
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(
        encoded,
        json!({ "kind": "download_file", "host": "example.com", "path": ["a"] })
    );
    let parsed: ExtensionCapabilityContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(parsed, value);
}

#[test]
fn extension_capability_npm_install_serde() {
    let value = ExtensionCapabilityContent::NpmInstallPackage {
        package: "prettier".into(),
    };
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(
        encoded,
        json!({ "kind": "npm:install", "package": "prettier" })
    );
    let parsed: ExtensionCapabilityContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(parsed, value);
}

#[test]
fn extension_capability_rejects_unknown_kind() {
    assert!(
        serde_json::from_value::<ExtensionCapabilityContent>(json!({ "kind": "unknown" })).is_err()
    );
}

#[test]
fn delay_ms_parse_and_display_variants() {
    assert_eq!("250ms".parse::<DelayMs>().unwrap(), DelayMs(250));
    assert_eq!(" 250ms ".parse::<DelayMs>().unwrap(), DelayMs(250));
    assert_eq!("250".parse::<DelayMs>().unwrap(), DelayMs(250));
    assert_eq!(DelayMs(250).to_string(), "250ms");
    assert_eq!(DelayMs(0).to_string(), "0ms");
}

#[test]
fn delay_ms_rejects_invalid_strings() {
    for input in ["", "ms", "-1", "-1ms", "1.5ms", "1s", "abc", "1 2"] {
        assert!(
            input.parse::<DelayMs>().is_err(),
            "expected error for {input:?}"
        );
    }
}

#[test]
fn delay_ms_serde_and_default_and_merge() {
    assert_eq!(DelayMs::default(), DelayMs(0));
    assert_eq!(serde_json::to_value(DelayMs(42)).unwrap(), json!(42));
    assert_eq!(
        serde_json::from_value::<DelayMs>(json!(42)).unwrap(),
        DelayMs(42)
    );
    let mut value = DelayMs(1);
    value.merge_from(&DelayMs(2));
    assert_eq!(value, DelayMs(2));
}

#[test]
fn pixel_setting_display_rounds_to_two_decimals() {
    assert_eq!(PixelSetting(1.234).to_string(), "1.23");
    assert_eq!(PixelSetting(1.235).to_string(), "1.24");
    assert_eq!(PixelSetting(2.5).to_string(), "2.5");
    assert_eq!(PixelSetting(0.0).to_string(), "0");
    assert_eq!(PixelSetting(-1.234).to_string(), "-1.23");
}

#[test]
fn pixel_setting_serde_rounds_to_two_decimals() {
    assert_eq!(
        serde_json::to_value(PixelSetting(1.234)).unwrap(),
        json!(1.23)
    );
    assert_eq!(
        serde_json::from_value::<PixelSetting>(json!(1.23)).unwrap(),
        PixelSetting(1.23)
    );
}

#[test]
fn pixel_setting_parse_and_deref() {
    assert_eq!("12.5".parse::<PixelSetting>().unwrap(), PixelSetting(12.5));
    assert_eq!(*PixelSetting(4.0), 4.0);
    assert_eq!(PixelSetting::from(3.0), PixelSetting(3.0));
    assert!("bad".parse::<PixelSetting>().is_err());
}

#[test]
fn background_image_opacity_defaults_and_conversions() {
    assert_eq!(
        BackgroundImageOpacity::default(),
        BackgroundImageOpacity(15)
    );
    assert_eq!(BackgroundImageOpacity::MAX, 100);
    assert_eq!(BackgroundImageOpacity::from(42), BackgroundImageOpacity(42));
    assert_eq!(BackgroundImageOpacity(42).to_string(), "42");
    assert_eq!(
        serde_json::to_value(BackgroundImageOpacity(30)).unwrap(),
        json!(30)
    );
    assert_eq!(
        "30".parse::<BackgroundImageOpacity>().unwrap(),
        BackgroundImageOpacity(30)
    );
    assert!("thirty".parse::<BackgroundImageOpacity>().is_err());
}

#[test]
fn font_size_display_serialize_and_parse() {
    assert_eq!(FontSize(14.0).to_string(), "14.00");
    assert_eq!(FontSize(14.567).to_string(), "14.57");
    assert_eq!(
        serde_json::to_value(FontSize(14.567)).unwrap(),
        json!(14.57)
    );
    assert_eq!("14.5".parse::<FontSize>().unwrap(), FontSize(14.5));
    assert!("bad".parse::<FontSize>().is_err());
    assert_eq!(FontSize::from(16.0), FontSize(16.0));
}

#[test]
fn code_fade_display_serialize_and_parse() {
    assert_eq!(CodeFade(0.0).to_string(), "0.00");
    assert_eq!(CodeFade(0.456).to_string(), "0.46");
    assert_eq!(serde_json::to_value(CodeFade(0.456)).unwrap(), json!(0.46));
    assert_eq!("0.25".parse::<CodeFade>().unwrap(), CodeFade(0.25));
    assert!("bad".parse::<CodeFade>().is_err());
    assert_eq!(CodeFade::from(0.3), CodeFade(0.3));
}

#[test]
fn minimum_contrast_display_serialize_and_parse() {
    assert_eq!(MinimumContrast(45.0).to_string(), "45.0");
    assert_eq!(MinimumContrast(45.678).to_string(), "45.7");
    assert_eq!(
        serde_json::to_value(MinimumContrast(45.678)).unwrap(),
        json!(45.68)
    );
    assert_eq!(
        "60.5".parse::<MinimumContrast>().unwrap(),
        MinimumContrast(60.5)
    );
    assert!("bad".parse::<MinimumContrast>().is_err());
}

#[test]
fn inactive_opacity_display_serialize_and_parse() {
    assert_eq!(InactiveOpacity(1.0).to_string(), "1.0");
    assert_eq!(InactiveOpacity(0.456).to_string(), "0.5");
    assert_eq!(
        serde_json::to_value(InactiveOpacity(0.456)).unwrap(),
        json!(0.46)
    );
    assert_eq!(
        "0.25".parse::<InactiveOpacity>().unwrap(),
        InactiveOpacity(0.25)
    );
    assert!("bad".parse::<InactiveOpacity>().is_err());
}

#[test]
fn centered_padding_defaults_constants_and_format() {
    assert_eq!(
        CenteredPaddingSettings::default(),
        CenteredPaddingSettings(0.2)
    );
    assert_eq!(CenteredPaddingSettings::MIN_PADDING, 0.0);
    assert_eq!(CenteredPaddingSettings::MAX_PADDING, 0.4);
    assert_eq!(CenteredPaddingSettings(0.2).to_string(), "0.20");
    assert_eq!(CenteredPaddingSettings(0.123).to_string(), "0.12");
    assert_eq!(
        serde_json::to_value(CenteredPaddingSettings(0.2)).unwrap(),
        json!(0.2)
    );
    assert_eq!(
        "0.3".parse::<CenteredPaddingSettings>().unwrap(),
        CenteredPaddingSettings(0.3)
    );
}

#[test]
fn centered_padding_schema_documents_range() {
    let schema = serde_json::to_value(schemars::schema_for!(CenteredPaddingSettings)).unwrap();
    let minimum = schema["minimum"].as_f64().unwrap();
    let maximum = schema["maximum"].as_f64().unwrap();
    let default = schema["default"].as_f64().unwrap();
    assert!((minimum - 0.0).abs() < 0.001, "minimum was {minimum}");
    assert!((maximum - 0.4).abs() < 0.001, "maximum was {maximum}");
    assert!((default - 0.2).abs() < 0.001, "default was {default}");
}

#[test]
fn font_weight_content_constants_and_display() {
    let expected = [
        (FontWeightContent::THIN, 100.0),
        (FontWeightContent::EXTRA_LIGHT, 200.0),
        (FontWeightContent::LIGHT, 300.0),
        (FontWeightContent::NORMAL, 400.0),
        (FontWeightContent::MEDIUM, 500.0),
        (FontWeightContent::SEMIBOLD, 600.0),
        (FontWeightContent::BOLD, 700.0),
        (FontWeightContent::EXTRA_BOLD, 800.0),
        (FontWeightContent::BLACK, 900.0),
    ];
    for (weight, value) in expected {
        assert_eq!(weight.0, value);
        assert_eq!(weight, FontWeightContent(value));
        assert_eq!(weight.to_string(), value.to_string());
    }
    assert_eq!(FontWeightContent::default(), FontWeightContent::NORMAL);
    assert_eq!(FontWeightContent::from(550.0), FontWeightContent(550.0));
}

#[test]
fn font_weight_serde_and_parse() {
    assert_eq!(
        serde_json::to_value(FontWeightContent(600.0)).unwrap(),
        json!(600.0)
    );
    assert_eq!(
        serde_json::from_value::<FontWeightContent>(json!(600.0)).unwrap(),
        FontWeightContent(600.0)
    );
    assert_eq!(
        "600".parse::<FontWeightContent>().unwrap(),
        FontWeightContent(600.0)
    );
    assert!("heavy".parse::<FontWeightContent>().is_err());
}

#[test]
fn theme_color_conversions_and_display() {
    let color = ThemeColor::from("#336699");
    assert_eq!(&*color, "#336699");
    assert_eq!(color.to_string(), "#336699");
    assert_eq!(String::from(color.clone()), "#336699");
    assert_eq!(
        ThemeColor::from(String::from("#abcdef")),
        ThemeColor::from("#abcdef")
    );
    assert_eq!(serde_json::to_value(&color).unwrap(), json!("#336699"));
    assert_eq!(
        serde_json::from_value::<ThemeColor>(json!("#336699")).unwrap(),
        color
    );
}

#[test]
fn theme_color_try_into_rgba() {
    let rgba = gpui::Rgba::try_from(&ThemeColor::from("#ff0000")).unwrap();
    assert_eq!((rgba.r, rgba.g, rgba.b, rgba.a), (1.0, 0.0, 0.0, 1.0));
    let invalid = gpui::Rgba::try_from(&ThemeColor::from("not-a-color"));
    assert!(invalid.is_err());
}

#[test]
fn theme_color_schema_names_color_and_has_pattern() {
    let schema = serde_json::to_value(schemars::schema_for!(ThemeColor)).unwrap();
    assert_eq!(schema["format"], json!("color"));
    assert!(schema["pattern"].as_str().unwrap().contains("{6}"));
}

#[test]
fn font_family_name_conversions() {
    let name = FontFamilyName::from("JetBrains Mono".to_string());
    assert_eq!(name.as_ref(), "JetBrains Mono");
    assert_eq!(String::from(name.clone()), "JetBrains Mono");
    assert_eq!(
        serde_json::to_value(&name).unwrap(),
        json!("JetBrains Mono")
    );
    assert_eq!(
        serde_json::from_value::<FontFamilyName>(json!("JetBrains Mono")).unwrap(),
        name
    );
    assert_eq!(name, FontFamilyName(Arc::from("JetBrains Mono")));
}

#[test]
fn theme_and_icon_theme_name_serde() {
    let theme = ThemeName(Arc::from("One Dark"));
    assert_eq!(serde_json::to_value(&theme).unwrap(), json!("One Dark"));
    assert_eq!(
        serde_json::from_value::<ThemeName>(json!("One Dark")).unwrap(),
        theme
    );
    let icon = IconThemeName(Arc::from("Icons"));
    assert_eq!(serde_json::to_value(&icon).unwrap(), json!("Icons"));
    assert_eq!(
        serde_json::from_value::<IconThemeName>(json!("Icons")).unwrap(),
        icon
    );
}

#[test]
fn font_features_deserialize_bool_and_integer_values() {
    let features: FontFeaturesContent = serde_json::from_value(json!({
        "liga": true,
        "kern": 2,
        "dlig": false,
        "calt": 0
    }))
    .unwrap();
    assert_eq!(features.0.get("liga"), Some(&1));
    assert_eq!(features.0.get("kern"), Some(&2));
    assert_eq!(features.0.get("dlig"), Some(&0));
    assert_eq!(features.0.get("calt"), Some(&0));
}

#[test]
fn font_features_skips_null_values_and_malformed_tags() {
    let features: FontFeaturesContent = serde_json::from_value(json!({
        "liga": null,
        "bad": 1,
        "toolong": 1,
        "abc": 1,
        "ab-c": 1,
        "kern": 5
    }))
    .unwrap();
    assert_eq!(features.0.len(), 1);
    assert_eq!(features.0.get("kern"), Some(&5));
}

#[test]
fn font_features_skips_out_of_range_and_non_integer_values() {
    let features: FontFeaturesContent = serde_json::from_value(json!({
        "liga": 4294967296u64,
        "kern": -1,
        "calt": 1.5,
        "zero": 0
    }))
    .unwrap();
    assert_eq!(features.0.len(), 1);
    assert_eq!(features.0.get("zero"), Some(&0));
}

#[test]
fn font_features_rejects_non_map_input() {
    assert!(serde_json::from_value::<FontFeaturesContent>(json!([])).is_err());
    assert!(serde_json::from_value::<FontFeaturesContent>(json!("liga")).is_err());
}

#[test]
fn font_features_rejects_string_values() {
    assert!(serde_json::from_value::<FontFeaturesContent>(json!({ "liga": "yes" })).is_err());
}

#[test]
fn font_features_serializes_as_plain_object() {
    let features = FontFeaturesContent(IndexMap::from_iter([
        ("liga".to_string(), 1),
        ("kern".to_string(), 2),
    ]));
    assert_eq!(
        serde_json::to_value(&features).unwrap(),
        json!({ "liga": 1, "kern": 2 })
    );
}

#[test]
fn font_features_schema_constrains_tags_and_values() {
    let schema = serde_json::to_value(schemars::schema_for!(FontFeaturesContent)).unwrap();
    let pattern = &schema["patternProperties"]["[0-9a-zA-Z]{4}$"];
    assert_eq!(pattern["minimum"], json!(0));
    assert_eq!(pattern["multipleOf"], json!(1));
    assert_eq!(schema["additionalProperties"], json!(false));
}

#[test]
fn highlight_style_empty_checks_all_fields() {
    assert!(HighlightStyleContent::default().is_empty());
    assert!(
        !HighlightStyleContent {
            color: Some("#ffffff".into()),
            ..Default::default()
        }
        .is_empty()
    );
    assert!(
        !HighlightStyleContent {
            background_color: Some("#000000".into()),
            ..Default::default()
        }
        .is_empty()
    );
    assert!(
        !HighlightStyleContent {
            font_style: Some(FontStyleContent::Italic),
            ..Default::default()
        }
        .is_empty()
    );
    assert!(
        !HighlightStyleContent {
            font_weight: Some(FontWeightContent::BOLD),
            ..Default::default()
        }
        .is_empty()
    );
}

#[test]
fn highlight_style_invalid_optional_fields_become_none() {
    let style: HighlightStyleContent = serde_json::from_value(json!({
        "color": "#ffffff",
        "background_color": 123,
        "font_style": "sideways",
        "font_weight": "heavy"
    }))
    .unwrap();
    assert_eq!(style.color, Some(ThemeColor::from("#ffffff")));
    assert_eq!(style.background_color, None);
    assert_eq!(style.font_style, None);
    assert_eq!(style.font_weight, None);
}

#[test]
fn highlight_style_valid_fields_parse() {
    let style: HighlightStyleContent = serde_json::from_value(json!({
        "color": "#ffffff",
        "background_color": "#000000",
        "font_style": "italic",
        "font_weight": 700
    }))
    .unwrap();
    assert_eq!(style.color, Some(ThemeColor::from("#ffffff")));
    assert_eq!(style.background_color, Some(ThemeColor::from("#000000")));
    assert_eq!(style.font_style, Some(FontStyleContent::Italic));
    assert_eq!(style.font_weight, Some(FontWeightContent::BOLD));
}

#[test]
fn highlight_style_serialization_omits_none_optional_style_fields() {
    let style = HighlightStyleContent {
        color: Some("#ffffff".into()),
        ..Default::default()
    };
    let encoded = serde_json::to_value(&style).unwrap();
    assert_eq!(encoded.get("color"), Some(&json!("#ffffff")));
    assert!(encoded.get("background_color").is_none());
    assert!(encoded.get("font_style").is_none());
    assert!(encoded.get("font_weight").is_none());
}

#[test]
fn theme_style_content_parses_flattened_sections() {
    let style: ThemeStyleContent = serde_json::from_value(json!({
        "background.appearance": "blurred",
        "elevated_surface.background": "#112233",
        "background": "#000000",
        "conflict": "#ff0000",
        "error.background": "#220000",
        "syntax": {
            "keyword": { "color": "#ff00ff", "font_style": "italic" }
        },
        "players": [ { "cursor": "#ffffff", "background": "#000000", "selection": "#111111" } ],
        "accents": [ "#abcdef" ]
    }))
    .unwrap();
    assert_eq!(
        style.window_background_appearance,
        Some(WindowBackgroundContent::Blurred)
    );
    assert_eq!(
        style.colors.elevated_surface_background,
        Some(ThemeColor::from("#112233"))
    );
    assert_eq!(style.colors.background, Some(ThemeColor::from("#000000")));
    assert_eq!(style.status.conflict, Some(ThemeColor::from("#ff0000")));
    assert_eq!(
        style.status.error_background,
        Some(ThemeColor::from("#220000"))
    );
    let keyword = style.syntax.get("keyword").unwrap();
    assert_eq!(keyword.color, Some(ThemeColor::from("#ff00ff")));
    assert_eq!(keyword.font_style, Some(FontStyleContent::Italic));
    assert_eq!(style.players.len(), 1);
    assert_eq!(style.players[0].cursor, Some(ThemeColor::from("#ffffff")));
    assert_eq!(
        style.accents,
        vec![AccentContent(Some(ThemeColor::from("#abcdef")))]
    );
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
fn glass_settings_content_defaults_to_empty() {
    let content = GlassSettingsContent::default();
    assert_eq!(content.tint, None);
    assert_eq!(content.native, None);
    assert_eq!(content.blur_radius, None);
    assert_eq!(content.refraction, None);
}

#[test]
fn glass_settings_content_partial_deserialization_and_roundtrip() {
    let content: GlassSettingsContent = serde_json::from_value(json!({
        "tint": 35,
        "blur_radius": 12.5
    }))
    .unwrap();
    assert_eq!(content.tint, Some(35));
    assert_eq!(content.native, None);
    assert_eq!(content.blur_radius, Some(12.5));
    assert_eq!(content.refraction, None);
    let encoded = serde_json::to_value(&content).unwrap();
    assert_eq!(
        serde_json::from_value::<GlassSettingsContent>(encoded).unwrap(),
        content
    );
}

#[test]
fn glass_settings_content_invalid_field_type_is_rejected() {
    assert!(serde_json::from_value::<GlassSettingsContent>(json!({ "tint": "thirty" })).is_err());
    assert!(serde_json::from_value::<GlassSettingsContent>(json!({ "native": "yes" })).is_err());
}

#[test]
fn theme_settings_content_parses_font_and_appearance_fields() {
    let content: ThemeSettingsContent = serde_json::from_value(json!({
        "ui_font_size": 14,
        "ui_font_family": "Inter",
        "ui_font_fallbacks": ["Arial"],
        "ui_font_features": { "liga": true },
        "ui_font_weight": 500,
        "buffer_font_size": 13.5,
        "buffer_font_family": "JetBrains Mono",
        "buffer_font_fallbacks": ["Menlo"],
        "buffer_font_weight": 600,
        "buffer_line_height": { "custom": 1.4 },
        "buffer_font_features": { "calt": 0 },
        "unstable.ui_density": "compact",
        "unnecessary_code_fade": 0.5,
        "theme": "One Dark",
        "icon_theme": { "mode": "dark", "light": "Light", "dark": "Dark" }
    }))
    .unwrap();
    assert_eq!(content.ui_font_size, Some(FontSize(14.0)));
    assert_eq!(
        content.ui_font_family,
        Some(FontFamilyName(Arc::from("Inter")))
    );
    assert_eq!(
        content.ui_font_fallbacks,
        Some(vec![FontFamilyName(Arc::from("Arial"))])
    );
    assert_eq!(
        content.ui_font_features.as_ref().unwrap().0.get("liga"),
        Some(&1)
    );
    assert_eq!(content.ui_font_weight, Some(FontWeightContent(500.0)));
    assert_eq!(content.buffer_font_size, Some(FontSize(13.5)));
    assert_eq!(
        content.buffer_font_family,
        Some(FontFamilyName(Arc::from("JetBrains Mono")))
    );
    assert_eq!(
        content.buffer_font_fallbacks,
        Some(vec![FontFamilyName(Arc::from("Menlo"))])
    );
    assert_eq!(content.buffer_font_weight, Some(FontWeightContent(600.0)));
    assert_eq!(
        content.buffer_line_height,
        Some(BufferLineHeight::Custom(1.4))
    );
    assert_eq!(
        content.buffer_font_features.as_ref().unwrap().0.get("calt"),
        Some(&0)
    );
    assert_eq!(content.ui_density, Some(UiDensity::Compact));
    assert_eq!(content.unnecessary_code_fade, Some(CodeFade(0.5)));
    assert_eq!(
        content.theme,
        Some(ThemeSelection::Static(ThemeName(Arc::from("One Dark"))))
    );
    assert_eq!(
        content.icon_theme,
        Some(IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::Dark,
            light: IconThemeName(Arc::from("Light")),
            dark: IconThemeName(Arc::from("Dark"))
        })
    );
}

#[test]
fn theme_settings_content_schema_exposes_defaults_and_renamed_fields() {
    let schema = serde_json::to_value(schemars::schema_for!(ThemeSettingsContent)).unwrap();
    let properties = &schema["properties"];
    assert_eq!(properties["ui_font_weight"]["default"], json!(400.0));
    assert_eq!(properties["buffer_font_weight"]["default"], json!(400.0));
    assert_eq!(properties["ui_font_features"]["default"], json!({}));
    assert_eq!(properties["buffer_font_features"]["default"], json!({}));
    assert!(properties.get("ui_font_fallbacks").is_some());
    assert!(properties.get("buffer_font_fallbacks").is_some());
    assert!(properties.get("unstable.ui_density").is_some());
    assert!(properties.get("experimental.theme_overrides").is_some());
    assert!(properties.get("theme_overrides").is_some());
    assert!(properties.get("ui_density").is_none());
}

#[test]
fn ui_density_serde_aliases_and_spacing_ratio() {
    assert_eq!(UiDensity::default(), UiDensity::Default);
    assert_eq!(UiDensity::Compact.spacing_ratio(), 0.75);
    assert_eq!(UiDensity::Default.spacing_ratio(), 1.0);
    assert_eq!(UiDensity::Comfortable.spacing_ratio(), 1.25);
    assert_eq!(
        serde_json::from_value::<UiDensity>(json!("compact")).unwrap(),
        UiDensity::Compact
    );
    assert_eq!(
        serde_json::from_value::<UiDensity>(json!("default")).unwrap(),
        UiDensity::Default
    );
    assert_eq!(
        serde_json::from_value::<UiDensity>(json!("comfortable")).unwrap(),
        UiDensity::Comfortable
    );
    assert!(serde_json::from_value::<UiDensity>(json!("dense")).is_err());
}

#[test]
fn settings_content_parses_fallible_option_fields_and_records_errors() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        "hide_mouse": 123,
        "glass": { "tint": "nope" },
        "vim_mode": true
    }"#,
    );
    let content = content.expect("invalid option fields are dropped");
    assert_eq!(content.hide_mouse, None);
    assert_eq!(content.glass.as_ref().and_then(|glass| glass.tint), None);
    assert_eq!(content.vim_mode, Some(true));
    let ParseStatus::Failed { error } = status else {
        panic!("expected failed status");
    };
    assert!(error.contains("invalid type"));
}

#[test]
fn settings_content_reports_multiple_fallible_errors_on_separate_lines() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        "hide_mouse": 1,
        "reduce_motion": 2,
        "glass": 3
    }"#,
    );
    let content = content.expect("fallback content");
    assert_eq!(content.hide_mouse, None);
    assert_eq!(content.reduce_motion, None);
    assert_eq!(content.glass, None);
    let ParseStatus::Failed { error } = status else {
        panic!("expected failed status");
    };
    assert_eq!(error.lines().count(), 3, "unexpected error: {error}");
}

#[test]
fn settings_content_parses_valid_options_without_errors() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        "hide_mouse": "never",
        "reduce_motion": "off",
        "vim_mode": true,
        "glass": { "tint": 30, "native": false },
        "terminal": { "shell": { "program": "/bin/zsh" }, "font_size": 12.5 }
    }"#,
    );
    assert_eq!(status, ParseStatus::Success);
    let content = content.expect("valid settings");
    assert_eq!(content.hide_mouse, Some(HideMouseMode::Never));
    assert_eq!(content.reduce_motion, Some(ReduceMotionMode::Off));
    assert_eq!(content.vim_mode, Some(true));
    let glass = content.glass.unwrap();
    assert_eq!(glass.tint, Some(30));
    assert_eq!(glass.native, Some(false));
    let terminal = content.terminal.unwrap();
    assert_eq!(
        terminal.project.shell,
        Some(Shell::Program("/bin/zsh".into()))
    );
    assert_eq!(terminal.font_size, Some(FontSize(12.5)));
}

#[test]
fn settings_content_accepts_comments_and_trailing_commas() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        // a comment
        "hide_mouse": "on_typing",
        "vim_mode": true,
    }"#,
    );
    assert_eq!(status, ParseStatus::Success);
    let content = content.expect("lenient parse");
    assert_eq!(content.hide_mouse, Some(HideMouseMode::OnTyping));
    assert_eq!(content.vim_mode, Some(true));
}

#[test]
fn settings_content_rejects_trailing_tokens_after_json_document() {
    let (content, status) = parse_json::<SettingsContent>(r#"{"vim_mode": true} trailing"#);
    assert!(content.is_none());
    let ParseStatus::Failed { error } = status else {
        panic!("expected failure");
    };
    assert!(
        error.contains("trailing characters"),
        "unexpected error: {error}"
    );
}

#[test]
fn settings_content_rejects_non_object_root() {
    let (content, status) = parse_json::<SettingsContent>("[]");
    assert!(content.is_none());
    assert!(matches!(status, ParseStatus::Failed { .. }));
    let (content, status) = parse_json::<SettingsContent>("null");
    assert!(content.is_none());
    assert!(matches!(status, ParseStatus::Failed { .. }));
}

#[test]
fn settings_content_ignores_unknown_top_level_keys() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        "unknown_key": 42,
        "hide_mouse": "on_typing"
    }"#,
    );
    assert_eq!(status, ParseStatus::Success);
    assert_eq!(content.unwrap().hide_mouse, Some(HideMouseMode::OnTyping));
}

#[test]
fn settings_content_root_trait_parses_comments() {
    let parsed = <SettingsContent as RootUserSettings>::parse_json_with_comments(
        r#"{
        // comment
        "vim_mode": true
    }"#,
    )
    .unwrap();
    assert_eq!(parsed.vim_mode, Some(true));
}

#[test]
fn optional_settings_content_root_parses_null_and_object() {
    let (value, status) = <Option<SettingsContent> as RootUserSettings>::parse_json("null");
    assert_eq!(status, ParseStatus::Success);
    assert_eq!(value, Some(None));
    let (value, status) =
        <Option<SettingsContent> as RootUserSettings>::parse_json(r#"{"vim_mode": true}"#);
    assert_eq!(status, ParseStatus::Success);
    assert_eq!(value.unwrap().unwrap().vim_mode, Some(true));
}

#[test]
fn settings_content_serialization_skips_feature_flags() {
    let mut content = SettingsContent::default();
    content.vim_mode = Some(true);
    content.feature_flags = Some(json!({ "flag": true }));
    let encoded = serde_json::to_value(&content).unwrap();
    assert_eq!(encoded.get("vim_mode"), Some(&json!(true)));
    assert!(encoded.get("feature_flags").is_none());
    let decoded: SettingsContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.vim_mode, Some(true));
    assert_eq!(decoded.feature_flags, None);
}

#[test]
fn settings_content_languages_mut_accesses_language_map() {
    let mut content = SettingsContent::default();
    content.languages_mut().insert(
        "Rust".into(),
        LanguageSettingsContent {
            hard_tabs: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(
        content
            .project
            .all_languages
            .languages
            .0
            .get("Rust")
            .unwrap()
            .hard_tabs,
        Some(true)
    );
    content.languages_mut().get_mut("Rust").unwrap().hard_tabs = Some(false);
    assert_eq!(
        content
            .project
            .all_languages
            .languages
            .0
            .get("Rust")
            .unwrap()
            .hard_tabs,
        Some(false)
    );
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

#[test]
fn release_channel_overrides_keys_and_accessors() {
    assert_eq!(
        ReleaseChannelOverrides::OVERRIDE_KEYS,
        &["dev", "nightly", "preview", "stable"][..]
    );
    let mut overrides = ReleaseChannelOverrides::default();
    overrides.nightly = Some(Box::new(SettingsContent {
        vim_mode: Some(true),
        ..Default::default()
    }));
    assert_eq!(
        overrides
            .get_by_key("nightly")
            .and_then(|content| content.vim_mode),
        Some(true)
    );
    assert!(overrides.get_by_key("dev").is_none());
    assert!(overrides.get_by_key("unknown").is_none());
}

#[test]
fn platform_overrides_keys_and_accessors() {
    assert_eq!(
        PlatformOverrides::OVERRIDE_KEYS,
        &["macos", "linux", "windows"][..]
    );
    let mut overrides = PlatformOverrides::default();
    overrides.linux = Some(Box::new(SettingsContent {
        vim_mode: Some(true),
        ..Default::default()
    }));
    for key in ["macos", "windows", "other"] {
        assert!(overrides.get_by_key(key).is_none());
    }
    assert_eq!(
        overrides
            .get_by_key("linux")
            .and_then(|content| content.vim_mode),
        Some(true)
    );
}

#[test]
fn user_settings_content_parses_platform_and_channel_overrides() {
    let (user, status) = parse_json::<UserSettingsContent>(
        r#"{
        "vim_mode": true,
        "dev": { "vim_mode": false },
        "stable": { "hide_mouse": "never" },
        "macos": { "vim_mode": false },
        "windows": { "hide_mouse": "on_typing" }
    }"#,
    );
    assert_eq!(status, ParseStatus::Success);
    let user = user.unwrap();
    assert_eq!(user.content.vim_mode, Some(true));
    assert_eq!(
        user.release_channel_overrides
            .dev
            .as_ref()
            .unwrap()
            .vim_mode,
        Some(false)
    );
    assert_eq!(
        user.release_channel_overrides
            .stable
            .as_ref()
            .unwrap()
            .hide_mouse,
        Some(HideMouseMode::Never)
    );
    assert!(user.release_channel_overrides.nightly.is_none());
    assert_eq!(
        user.platform_overrides.macos.as_ref().unwrap().vim_mode,
        Some(false)
    );
    assert_eq!(
        user.platform_overrides.windows.as_ref().unwrap().hide_mouse,
        Some(HideMouseMode::OnTyping)
    );
    assert!(user.platform_overrides.linux.is_none());
}

#[test]
fn user_settings_content_invalid_overrides_are_rejected() {
    assert!(serde_json::from_value::<UserSettingsContent>(json!({ "dev": 123 })).is_err());
    assert!(serde_json::from_value::<UserSettingsContent>(json!({ "macos": "nope" })).is_err());
}

#[test]
fn user_settings_content_serialize_roundtrips_overrides() {
    let user = UserSettingsContent {
        content: Box::new(SettingsContent {
            vim_mode: Some(true),
            ..Default::default()
        }),
        release_channel_overrides: ReleaseChannelOverrides {
            preview: Some(Box::new(SettingsContent {
                hide_mouse: Some(HideMouseMode::Never),
                ..Default::default()
            })),
            ..Default::default()
        },
        platform_overrides: PlatformOverrides {
            linux: Some(Box::new(SettingsContent {
                reduce_motion: Some(ReduceMotionMode::On),
                ..Default::default()
            })),
            ..Default::default()
        },
    };
    let encoded = serde_json::to_value(&user).unwrap();
    let decoded: UserSettingsContent = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.content.vim_mode, Some(true));
    assert_eq!(
        decoded
            .release_channel_overrides
            .preview
            .unwrap()
            .hide_mouse,
        Some(HideMouseMode::Never)
    );
    assert_eq!(
        decoded.platform_overrides.linux.unwrap().reduce_motion,
        Some(ReduceMotionMode::On)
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
fn settings_content_named_deserialize_keys_contains_expected_options() {
    for key in [
        "hide_mouse",
        "glass",
        "terminal",
        "title_bar",
        "vim_mode",
        "which_key",
        "feature_flags",
    ] {
        assert!(
            SettingsContent::NAMED_DESERIALIZE_KEYS.contains(&key),
            "missing {key}"
        );
    }
    assert!(!SettingsContent::NAMED_DESERIALIZE_KEYS.contains(&"project"));
}

#[test]
fn title_bar_settings_parse_button_layout_and_flags() {
    let content: TitleBarSettingsContent = serde_json::from_value(json!({
        "button_layout": "standard",
        "show_menus": true,
        "height": 36,
        "icon_size": 16
    }))
    .unwrap();
    assert_eq!(
        content.button_layout,
        Some(WindowButtonLayoutContent::Standard)
    );
    assert_eq!(content.show_menus, Some(true));
    assert_eq!(content.height, Some(36));
    assert_eq!(content.icon_size, Some(16));
}

#[test]
fn title_bar_button_layout_custom_roundtrip_through_settings() {
    let content: TitleBarSettingsContent = serde_json::from_value(json!({
        "button_layout": "close:minimize,maximize"
    }))
    .unwrap();
    assert_eq!(
        content.button_layout,
        Some(WindowButtonLayoutContent::Custom(
            "close:minimize,maximize".into()
        ))
    );
    let encoded = serde_json::to_value(&content).unwrap();
    assert_eq!(encoded["button_layout"], json!("close:minimize,maximize"));
}

#[test]
fn title_bar_button_layout_schema_accepts_known_and_custom_strings() {
    let schema = serde_json::to_value(schemars::schema_for!(WindowButtonLayoutContent)).unwrap();
    let any_of = schema["anyOf"].as_array().unwrap();
    assert_eq!(any_of[0]["enum"], json!(["platform_default", "standard"]));
    assert_eq!(any_of[1]["type"], json!("string"));
}

#[test]
fn modifiers_content_defaults_to_no_modifiers() {
    let modifiers = ModifiersContent::default();
    assert!(!modifiers.control);
    assert!(!modifiers.alt);
    assert!(!modifiers.shift);
    assert!(!modifiers.platform);
    assert!(!modifiers.function);
}

#[test]
fn modifiers_content_deserializes_partial_and_full_flags() {
    let partial: ModifiersContent = serde_json::from_value(json!({ "shift": true })).unwrap();
    assert!(partial.shift);
    assert!(!partial.control);
    let full: ModifiersContent = serde_json::from_value(json!({
        "control": true, "alt": true, "shift": true, "platform": true, "function": true
    }))
    .unwrap();
    assert_eq!(
        full,
        ModifiersContent {
            control: true,
            alt: true,
            shift: true,
            platform: true,
            function: true
        }
    );
}

#[test]
fn language_settings_default_is_all_none() {
    let settings = LanguageSettingsContent::default();
    assert_eq!(settings.tab_size, None);
    assert_eq!(settings.hard_tabs, None);
    assert_eq!(settings.formatter, None);
    assert_eq!(settings.format_on_save, None);
    assert_eq!(settings.language_servers, None);
}

#[test]
fn language_settings_parse_wrap_and_formatter_fields() {
    let settings: LanguageSettingsContent = serde_json::from_value(json!({
        "tab_size": 2,
        "hard_tabs": true,
        "soft_wrap": "bounded",
        "soft_wrap_indent": "extra_one",
        "preferred_line_length": 100,
        "formatter": ["prettier", { "external": { "command": "fmt", "arguments": ["--write"] } }],
        "format_on_save": "modifications_if_available",
        "line_ending": "prefer_crlf",
        "allow_rewrap": "in_selections",
        "auto_indent": "preserve_indent",
        "semantic_tokens": "combined",
        "document_symbols": "on",
        "document_folding_ranges": "on",
        "show_whitespaces": "boundary"
    }))
    .unwrap();
    assert_eq!(settings.tab_size, NonZeroU32::new(2));
    assert_eq!(settings.hard_tabs, Some(true));
    assert_eq!(settings.soft_wrap, Some(SoftWrap::Bounded));
    assert_eq!(settings.soft_wrap_indent, Some(SoftWrapIndent::ExtraOne));
    assert_eq!(settings.preferred_line_length, Some(100));
    let formatter = settings.formatter.unwrap();
    assert_eq!(formatter.as_ref().len(), 2);
    assert_eq!(formatter.as_ref()[0], Formatter::Prettier);
    assert_eq!(
        formatter.as_ref()[1],
        Formatter::External {
            command: "fmt".into(),
            arguments: Some(vec!["--write".into()])
        }
    );
    assert_eq!(
        settings.format_on_save,
        Some(FormatOnSave::ModificationsIfAvailable)
    );
    assert_eq!(settings.line_ending, Some(LineEndingSetting::PreferCrlf));
    assert_eq!(settings.allow_rewrap, Some(RewrapBehavior::InSelections));
    assert_eq!(settings.auto_indent, Some(AutoIndentMode::PreserveIndent));
    assert_eq!(settings.semantic_tokens, Some(SemanticTokens::Combined));
    assert_eq!(settings.document_symbols, Some(DocumentSymbols::On));
    assert_eq!(
        settings.document_folding_ranges,
        Some(DocumentFoldingRanges::On)
    );
    assert_eq!(
        settings.show_whitespaces,
        Some(ShowWhitespaceSetting::Boundary)
    );
}

#[test]
fn language_settings_formatter_single_and_list_serde() {
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!("auto")).unwrap(),
        FormatterList::Single(Formatter::Auto)
    );
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!("none")).unwrap(),
        FormatterList::Single(Formatter::None)
    );
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!("prettier")).unwrap(),
        FormatterList::Single(Formatter::Prettier)
    );
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!(["none", "auto"])).unwrap(),
        FormatterList::Vec(vec![Formatter::None, Formatter::Auto])
    );
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!("language_server")).unwrap(),
        FormatterList::Single(Formatter::LanguageServer(
            LanguageServerFormatterSpecifier::Current
        ))
    );
    assert_eq!(
        serde_json::from_value::<FormatterList>(json!({ "language_server": { "name": "ruff" } }))
            .unwrap(),
        FormatterList::Single(Formatter::LanguageServer(
            LanguageServerFormatterSpecifier::Specific {
                name: "ruff".into()
            }
        ))
    );
    assert!(serde_json::from_value::<FormatterList>(json!("unknown")).is_err());
    assert!(serde_json::from_value::<FormatterList>(json!(42)).is_err());
}

#[test]
fn language_settings_formatter_rejects_invalid_shapes() {
    assert!(serde_json::from_value::<Formatter>(json!({ "external": {} })).is_err());
    assert!(serde_json::from_value::<Formatter>(json!({ "code_action": 1 })).is_err());
    assert!(serde_json::from_value::<Formatter>(json!("")).is_err());
}

#[test]
fn language_settings_prettier_options_flatten() {
    let prettier: PrettierSettingsContent = serde_json::from_value(json!({
        "allowed": true,
        "parser": "babel",
        "plugins": ["prettier-plugin-a", "prettier-plugin-b"],
        "singleQuote": true,
        "tabWidth": 2
    }))
    .unwrap();
    assert_eq!(prettier.allowed, Some(true));
    assert_eq!(prettier.parser.as_deref(), Some("babel"));
    assert_eq!(prettier.plugins.as_ref().unwrap().len(), 2);
    let options = prettier.options.unwrap();
    assert_eq!(options.get("singleQuote"), Some(&json!(true)));
    assert_eq!(options.get("tabWidth"), Some(&json!(2)));
}

#[test]
fn configured_language_server_roundtrips_disabled_prefix() {
    let server = ConfiguredLanguageServer::new_disabled("pyright");
    let encoded = serde_json::to_string(&server).unwrap();
    assert_eq!(encoded, "\"!pyright\"");
    assert_eq!(
        serde_json::from_str::<ConfiguredLanguageServer>(&encoded).unwrap(),
        server
    );
    assert_eq!(
        ConfiguredLanguageServer::from("pyright"),
        ConfiguredLanguageServer::new("pyright")
    );
    assert_eq!(
        ConfiguredLanguageServer::from("!pyright"),
        ConfiguredLanguageServer::new_disabled("pyright")
    );
}

#[test]
fn release_channel_override_parse_error_is_reported_for_nested_settings() {
    let (user, status) = parse_json::<UserSettingsContent>(
        r#"{
        "dev": { "hide_mouse": 12 },
        "vim_mode": true
    }"#,
    );
    let user = user.expect("nested fallible content remains");
    assert_eq!(user.content.vim_mode, Some(true));
    assert_eq!(
        user.release_channel_overrides
            .dev
            .as_ref()
            .unwrap()
            .hide_mouse,
        None
    );
    assert!(matches!(status, ParseStatus::Failed { .. }));
}
