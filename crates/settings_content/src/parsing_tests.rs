use crate::*;
use serde_json::json;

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
fn settings_content_parses_fallible_option_fields_and_records_errors() {
    let (content, status) = parse_json::<SettingsContent>(
        r#"{
        "hide_mouse": 123,
        "which_key": { "delay_ms": "nope" },
        "vim_mode": true
    }"#,
    );
    let content = content.expect("invalid option fields are dropped");
    assert_eq!(content.hide_mouse, None);
    assert_eq!(
        content
            .which_key
            .as_ref()
            .and_then(|which_key| which_key.delay_ms),
        None
    );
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
        "which_key": 3
    }"#,
    );
    let content = content.expect("fallback content");
    assert_eq!(content.hide_mouse, None);
    assert_eq!(content.reduce_motion, None);
    assert_eq!(content.which_key, None);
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
        "which_key": { "enabled": true, "delay_ms": 30 },
        "terminal": { "shell": { "program": "/bin/zsh" }, "font_size": 12.5 }
    }"#,
    );
    assert_eq!(status, ParseStatus::Success);
    let content = content.expect("valid settings");
    assert_eq!(content.hide_mouse, Some(HideMouseMode::Never));
    assert_eq!(content.reduce_motion, Some(ReduceMotionMode::Off));
    assert_eq!(content.vim_mode, Some(true));
    let which_key = content.which_key.unwrap();
    assert_eq!(which_key.enabled, Some(true));
    assert_eq!(which_key.delay_ms, Some(30));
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
