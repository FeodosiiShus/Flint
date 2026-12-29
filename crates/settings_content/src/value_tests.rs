use crate::*;
use serde_json::json;

#[test]
fn old_spellings_of_setting_values_are_still_accepted() {
    fn check<T: serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(
        json: &str,
        expected: T,
    ) {
        assert_eq!(
            serde_json::from_str::<T>(json).ok(),
            Some(expected),
            "{json}"
        );
    }

    check("\"cmd\"", MultiCursorModifier::CmdOrCtrl);
    check("\"ctrl\"", MultiCursorModifier::CmdOrCtrl);
    check("\"preferred_line_length\"", SoftWrap::Bounded);
    check("\"none\"", RestoreOnStartupBehavior::EmptyTab);
    check("\"tree_sitter\"", DocumentSymbols::Off);
    check("\"language_server\"", DocumentSymbols::On);
}

#[test]
fn modal_width_to_pixels_small_is_base_width() {
    let px = gpui::px(200.);
    assert_eq!(ModalWidthContent::Small.to_pixels(px, gpui::px(1000.)), px);
}

#[test]
fn modal_width_to_pixels_full_is_window_width() {
    assert_eq!(
        ModalWidthContent::Full.to_pixels(gpui::px(200.), gpui::px(1000.)),
        gpui::px(1000.)
    );
}

#[test]
fn modal_width_to_pixels_medium_subtracts_1024() {
    assert_eq!(
        ModalWidthContent::Medium.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(976.)
    );
}

#[test]
fn modal_width_to_pixels_large_subtracts_768() {
    assert_eq!(
        ModalWidthContent::Large.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(1232.)
    );
}

#[test]
fn modal_width_to_pixels_xlarge_subtracts_512() {
    assert_eq!(
        ModalWidthContent::XLarge.to_pixels(gpui::px(200.), gpui::px(2000.)),
        gpui::px(1488.)
    );
}

#[test]
fn modal_width_to_pixels_clamps_to_base_width_for_narrow_window() {
    assert_eq!(
        ModalWidthContent::Medium.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
    assert_eq!(
        ModalWidthContent::Large.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
    assert_eq!(
        ModalWidthContent::XLarge.to_pixels(gpui::px(300.), gpui::px(800.)),
        gpui::px(300.)
    );
}

#[test]
fn relative_line_numbers_enabled_flags() {
    assert!(!RelativeLineNumbers::Disabled.enabled());
    assert!(RelativeLineNumbers::Enabled.enabled());
    assert!(RelativeLineNumbers::Wrapped.enabled());
}

#[test]
fn relative_line_numbers_wrapped_flags() {
    assert!(!RelativeLineNumbers::Disabled.wrapped());
    assert!(!RelativeLineNumbers::Enabled.wrapped());
    assert!(RelativeLineNumbers::Wrapped.wrapped());
}

#[test]
fn code_lens_off_is_disabled() {
    assert!(!CodeLens::Off.enabled());
    assert!(!CodeLens::Off.inline());
    assert!(!CodeLens::Off.show_in_menu());
}

#[test]
fn code_lens_on_is_enabled_inline() {
    assert!(CodeLens::On.enabled());
    assert!(CodeLens::On.inline());
    assert!(!CodeLens::On.show_in_menu());
}

#[test]
fn code_lens_menu_is_enabled_in_menu() {
    assert!(CodeLens::Menu.enabled());
    assert!(!CodeLens::Menu.inline());
    assert!(CodeLens::Menu.show_in_menu());
}

#[test]
fn line_ending_rejects_unknown_string() {
    assert!(serde_json::from_value::<LineEndingSetting>(json!("detect")).is_ok());
    assert!(serde_json::from_value::<LineEndingSetting>(json!("lf")).is_err());
    assert!(serde_json::from_value::<LineEndingSetting>(json!("prefer_LF")).is_err());
    assert!(serde_json::from_value::<LineEndingSetting>(json!(1)).is_err());
}

#[test]
fn formatter_list_as_ref_yields_all_entries() {
    assert_eq!(FormatterList::Single(Formatter::Auto).as_ref().len(), 1);
    assert_eq!(FormatterList::default().as_ref(), &[Formatter::Auto][..]);
    let list = FormatterList::Vec(vec![Formatter::None, Formatter::Prettier]);
    assert_eq!(list.as_ref(), &[Formatter::None, Formatter::Prettier]);
}

#[test]
fn inlay_hint_kind_name_roundtrip() {
    for kind in [InlayHintKind::Type, InlayHintKind::Parameter] {
        assert_eq!(InlayHintKind::from_name(kind.name()), Some(kind));
    }
}

#[test]
fn inlay_hint_kind_rejects_unknown_and_case_mismatch() {
    assert_eq!(InlayHintKind::from_name("Type"), None);
    assert_eq!(InlayHintKind::from_name(""), None);
    assert_eq!(InlayHintKind::from_name("parameter "), None);
}

#[test]
fn configured_language_server_from_str_and_serialize() {
    let enabled: ConfiguredLanguageServer = "rust-analyzer".into();
    assert_eq!(enabled, ConfiguredLanguageServer::new("rust-analyzer"));
    assert_eq!(
        serde_json::to_string(&enabled).unwrap(),
        "\"rust-analyzer\""
    );
    let disabled: ConfiguredLanguageServer = "!rust-analyzer".into();
    assert!(disabled.disabled);
    assert_eq!(disabled.name.as_ref(), "rust-analyzer");
    assert_eq!(
        serde_json::to_string(&disabled).unwrap(),
        "\"!rust-analyzer\""
    );
    let double_bang: ConfiguredLanguageServer = "!!x".into();
    assert!(double_bang.disabled);
    assert_eq!(double_bang.name.as_ref(), "!x");
}

#[test]
fn git_enabled_settings_defaults_enable_both() {
    let settings = GitEnabledSettings::default();
    assert!(settings.is_git_status_enabled());
    assert!(settings.is_git_diff_enabled());
}

#[test]
fn git_enabled_settings_disable_git_overrides_enable_flags() {
    let settings = GitEnabledSettings {
        disable_git: Some(true),
        enable_status: Some(true),
        enable_diff: Some(true),
    };
    assert!(!settings.is_git_status_enabled());
    assert!(!settings.is_git_diff_enabled());
}

#[test]
fn git_enabled_settings_can_disable_status_and_diff_independently() {
    let status_off = GitEnabledSettings {
        disable_git: None,
        enable_status: Some(false),
        enable_diff: None,
    };
    assert!(!status_off.is_git_status_enabled());
    assert!(status_off.is_git_diff_enabled());
    let diff_off = GitEnabledSettings {
        disable_git: Some(false),
        enable_status: None,
        enable_diff: Some(false),
    };
    assert!(diff_off.is_git_status_enabled());
    assert!(!diff_off.is_git_diff_enabled());
}

#[test]
fn path_hyperlink_regex_untagged_deserializes_string_and_array() {
    assert_eq!(
        serde_json::from_value::<PathHyperlinkRegex>(json!("abc")).unwrap(),
        PathHyperlinkRegex::SingleLine("abc".into())
    );
    assert_eq!(
        serde_json::from_value::<PathHyperlinkRegex>(json!(["a", "b"])).unwrap(),
        PathHyperlinkRegex::MultiLine(vec!["a".into(), "b".into()])
    );
}

#[test]
fn venv_settings_off_has_no_content() {
    assert!(VenvSettings::Off.as_option().is_none());
}

#[test]
fn venv_settings_on_fills_defaults() {
    let settings = VenvSettings::On {
        activate_script: None,
        venv_name: None,
        directories: None,
        conda_manager: None,
    };
    let content = settings.as_option().expect("on has content");
    assert_eq!(content.activate_script, ActivateScript::Default);
    assert_eq!(content.venv_name, "");
    assert!(content.directories.is_empty());
    assert_eq!(content.conda_manager, CondaManager::Auto);
}

#[test]
fn venv_settings_on_preserves_explicit_values() {
    let dirs = vec![std::path::PathBuf::from(".venv")];
    let settings = VenvSettings::On {
        activate_script: Some(ActivateScript::Fish),
        venv_name: Some("env".into()),
        directories: Some(dirs.clone()),
        conda_manager: Some(CondaManager::Mamba),
    };
    let content = settings.as_option().expect("on has content");
    assert_eq!(content.activate_script, ActivateScript::Fish);
    assert_eq!(content.venv_name, "env");
    assert_eq!(content.directories, dirs.as_slice());
    assert_eq!(content.conda_manager, CondaManager::Mamba);
}

#[test]
fn buffer_line_height_rejects_sub_one_custom() {
    for value in [0.0, 0.5, 0.99, -1.0] {
        let error = serde_json::from_value::<BufferLineHeight>(json!({ "custom": value }))
            .expect_err("must reject");
        assert!(error.to_string().contains("at least 1.0"));
    }
}

#[test]
fn buffer_line_height_accepts_exactly_one() {
    assert_eq!(
        serde_json::from_value::<BufferLineHeight>(json!({ "custom": 1.0 })).unwrap(),
        BufferLineHeight::Custom(1.0)
    );
}

#[test]
fn theme_selection_dynamic_serializes_and_defaults_mode() {
    let value = ThemeSelection::Dynamic {
        mode: ThemeAppearanceMode::System,
        light: ThemeName(std::sync::Arc::from("One Light")),
        dark: ThemeName(std::sync::Arc::from("One Dark")),
    };
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(
        encoded,
        json!({ "mode": "system", "light": "One Light", "dark": "One Dark" })
    );
    assert_eq!(
        serde_json::from_value::<ThemeSelection>(encoded).unwrap(),
        value
    );
    let without_mode = serde_json::from_value::<ThemeSelection>(
        json!({ "light": "One Light", "dark": "One Dark" }),
    )
    .unwrap();
    assert_eq!(without_mode, value);
}

#[test]
fn icon_theme_selection_dynamic_mode_defaults_to_system() {
    let parsed: IconThemeSelection =
        serde_json::from_value(json!({ "light": "L", "dark": "D" })).unwrap();
    assert_eq!(
        parsed,
        IconThemeSelection::Dynamic {
            mode: ThemeAppearanceMode::System,
            light: IconThemeName(std::sync::Arc::from("L")),
            dark: IconThemeName(std::sync::Arc::from("D")),
        }
    );
}

#[test]
fn close_without_items_platform_default_matches_macos() {
    assert_eq!(
        CloseWindowWhenNoItems::PlatformDefault.should_close(),
        cfg!(target_os = "macos")
    );
    assert!(CloseWindowWhenNoItems::CloseWindow.should_close());
    assert!(!CloseWindowWhenNoItems::KeepWindowOpen.should_close());
}

#[test]
fn cli_and_default_open_behavior_reject_unknown_strings() {
    assert!(serde_json::from_value::<CliDefaultOpenBehavior>(json!("existing")).is_err());
    assert!(serde_json::from_value::<DefaultOpenBehavior>(json!("new")).is_err());
    assert_eq!(
        serde_json::from_value::<CliDefaultOpenBehavior>(json!("existing_window")).unwrap(),
        CliDefaultOpenBehavior::ExistingWindow
    );
    assert_eq!(
        serde_json::from_value::<DefaultOpenBehavior>(json!("new_window")).unwrap(),
        DefaultOpenBehavior::NewWindow
    );
}

#[test]
fn autosave_should_save_on_close_except_off() {
    assert!(!AutosaveSetting::Off.should_save_on_close());
    assert!(AutosaveSetting::OnFocusChange.should_save_on_close());
    assert!(AutosaveSetting::OnWindowChange.should_save_on_close());
    assert!(
        AutosaveSetting::AfterDelay {
            milliseconds: DelayMs(250)
        }
        .should_save_on_close()
    );
}

#[test]
fn autosave_after_delay_roundtrips_milliseconds() {
    let value = AutosaveSetting::AfterDelay {
        milliseconds: DelayMs(750),
    };
    assert_eq!(
        serde_json::to_value(&value).unwrap(),
        json!({ "after_delay": { "milliseconds": 750 } })
    );
    assert_eq!(
        serde_json::from_value::<AutosaveSetting>(
            json!({ "after_delay": { "milliseconds": 750 } })
        )
        .unwrap(),
        value
    );
}

#[test]
fn last_window_closed_platform_default_follows_documented_platform_convention() {
    assert_eq!(
        OnLastWindowClosed::PlatformDefault.is_quit_app(),
        !cfg!(target_os = "macos")
    );
    assert!(OnLastWindowClosed::QuitApp.is_quit_app());
}

#[test]
fn folder_indicator_reports_visible_parts() {
    assert!(FolderIndicator::Icon.shows_icon());
    assert!(!FolderIndicator::Icon.shows_chevron());
    assert!(FolderIndicator::Chevron.shows_chevron());
    assert!(!FolderIndicator::Chevron.shows_icon());
    assert!(FolderIndicator::Both.shows_icon());
    assert!(FolderIndicator::Both.shows_chevron());
}

#[test]
fn project_panel_sort_conversions_preserve_each_variant() {
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::DirectoriesFirst),
        util::paths::SortMode::DirectoriesFirst
    );
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::Mixed),
        util::paths::SortMode::Mixed
    );
    assert_eq!(
        util::paths::SortMode::from(ProjectPanelSortMode::FilesFirst),
        util::paths::SortMode::FilesFirst
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Default),
        util::paths::SortOrder::Default
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Upper),
        util::paths::SortOrder::Upper
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Lower),
        util::paths::SortOrder::Lower
    );
    assert_eq!(
        util::paths::SortOrder::from(ProjectPanelSortOrder::Unicode),
        util::paths::SortOrder::Unicode
    );
}

#[test]
fn semantic_tokens_enabled_and_tree_sitter_flags() {
    assert!(!SemanticTokens::Off.enabled());
    assert!(SemanticTokens::Off.use_tree_sitter());
    assert!(SemanticTokens::Combined.enabled());
    assert!(SemanticTokens::Combined.use_tree_sitter());
    assert!(SemanticTokens::Full.enabled());
    assert!(!SemanticTokens::Full.use_tree_sitter());
}

#[test]
fn document_folding_and_symbols_flags() {
    assert!(!DocumentFoldingRanges::Off.enabled());
    assert!(DocumentFoldingRanges::On.enabled());
    assert!(!DocumentSymbols::Off.lsp_enabled());
    assert!(DocumentSymbols::On.lsp_enabled());
}

#[test]
fn window_button_layout_content_string_roundtrip() {
    for (content, string) in [
        (
            WindowButtonLayoutContent::PlatformDefault,
            "platform_default",
        ),
        (WindowButtonLayoutContent::Standard, "standard"),
        (
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into()),
            "close:minimize,maximize",
        ),
    ] {
        let encoded = String::from(content.clone());
        assert_eq!(encoded, string);
        assert_eq!(WindowButtonLayoutContent::from(encoded), content);
        let json = serde_json::to_string(&content).unwrap();
        assert_eq!(json, format!("\"{string}\""));
        assert_eq!(
            serde_json::from_str::<WindowButtonLayoutContent>(&json).unwrap(),
            content
        );
    }
}

#[test]
fn window_button_layout_into_layout_is_none_off_linux() {
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        assert!(
            WindowButtonLayoutContent::PlatformDefault
                .into_layout()
                .is_none()
        );
        assert!(WindowButtonLayoutContent::Standard.into_layout().is_none());
        assert!(
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into())
                .into_layout()
                .is_none()
        );
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        assert!(
            WindowButtonLayoutContent::PlatformDefault
                .into_layout()
                .is_none()
        );
        assert!(WindowButtonLayoutContent::Standard.into_layout().is_some());
        assert!(
            WindowButtonLayoutContent::Custom("close:minimize,maximize".into())
                .into_layout()
                .is_some()
        );
    }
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
