use serde_json::json;
use settings_content::{self, *};

use crate::{SettingsContent, VsCodeSettings, VsCodeSettingsSource};

fn vscode(content: &str) -> SettingsContent {
    VsCodeSettings::from_str(content, VsCodeSettingsSource::VsCode)
        .expect("valid vscode json")
        .settings_content()
}

fn platform_env_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "freebsd"
    }
}

#[test]
fn vscode_import_workspace_flags() {
    let content = vscode(
        r#"{
            "workbench.editor.restoreViewState": true,
            "workbench.editor.revealIfOpen": false,
            "window.nativeTabs": true,
            "window.titleSeparator": " — "
        }"#,
    );
    assert_eq!(content.workspace.restore_on_file_reopen, Some(true));
    assert_eq!(content.workspace.reveal_if_open, Some(false));
    assert_eq!(content.workspace.use_system_window_tabs, Some(true));
    assert_eq!(
        content.workspace.window_title_separator.as_deref(),
        Some(" — ")
    );
}

#[test]
fn vscode_import_workspace_flags_false_values() {
    let content = vscode(
        r#"{
            "workbench.editor.restoreViewState": false,
            "workbench.editor.revealIfOpen": true,
            "window.nativeTabs": false
        }"#,
    );
    assert_eq!(content.workspace.restore_on_file_reopen, Some(false));
    assert_eq!(content.workspace.reveal_if_open, Some(true));
    assert_eq!(content.workspace.use_system_window_tabs, Some(false));
}

type BoolSetting = fn(&SettingsContent) -> Option<bool>;

#[test]
fn vscode_switches_are_imported_into_their_settings() {
    let switches: &[(&str, BoolSetting)] = &[
        ("editor.parameterHints.enabled", |c| {
            c.editor.auto_signature_help
        }),
        ("workbench.editor.languageDetection", |c| {
            c.editor.language_detection
        }),
        ("editor.links", |c| c.editor.lsp_document_links),
        ("editor.roundedSelection", |c| c.editor.rounded_selection),
        ("editor.mouseWheelZoom", |c| c.editor.mouse_wheel_zoom),
        ("editor.selectionHighlight", |c| {
            c.editor.selection_highlight
        }),
        ("search.smartCase", |c| c.editor.use_smartcase_search),
        ("git.enabled", |c| {
            c.git_panel.as_ref().and_then(|g| g.button)
        }),
        ("search.useIgnoreFiles", |c| {
            c.editor.search.as_ref().and_then(|s| s.include_ignored)
        }),
        ("search.searchOnType", |c| {
            c.editor.search.as_ref().and_then(|s| s.search_on_type)
        }),
        ("workbench.editor.enablePreview", |c| {
            c.preview_tabs.as_ref().and_then(|p| p.enabled)
        }),
        ("workbench.editor.enablePreviewFromQuickOpen", |c| {
            c.preview_tabs
                .as_ref()
                .and_then(|p| p.enable_preview_from_file_finder)
        }),
        ("workbench.editor.enablePreviewFromCodeNavigation", |c| {
            c.preview_tabs
                .as_ref()
                .and_then(|p| p.enable_keep_preview_on_code_navigation)
        }),
        ("explorer.compactFolders", |c| {
            c.project_panel.as_ref().and_then(|p| p.auto_fold_dirs)
        }),
        ("explorer.autoReveal", |c| {
            c.project_panel.as_ref().and_then(|p| p.auto_reveal_entries)
        }),
        ("explorer.excludeGitIgnore", |c| {
            c.project_panel.as_ref().and_then(|p| p.hide_gitignore)
        }),
        ("workbench.editor.showIcons", |c| {
            c.tabs.as_ref().and_then(|t| t.file_icons)
        }),
        ("terminal.integrated.copyOnSelection", |c| {
            c.terminal.as_ref().and_then(|t| t.copy_on_select)
        }),
        ("terminal.integrated.macOptionIsMeta", |c| {
            c.terminal.as_ref().and_then(|t| t.option_as_meta)
        }),
        ("workbench.editor.restoreViewState", |c| {
            c.workspace.restore_on_file_reopen
        }),
        ("window.nativeTabs", |c| c.workspace.use_system_window_tabs),
        ("editor.formatOnPaste", |c| {
            c.project.all_languages.defaults.auto_indent_on_paste
        }),
        ("files.insertFinalNewline", |c| {
            c.project
                .all_languages
                .defaults
                .ensure_final_newline_on_save
        }),
        ("editor.trimAutoWhitespace", |c| {
            c.project
                .all_languages
                .defaults
                .remove_trailing_whitespace_on_save
        }),
        ("editor.bracketPairColorization.enabled", |c| {
            c.project.all_languages.defaults.colorize_brackets
        }),
        ("editor.suggestOnTriggerCharacters", |c| {
            c.project.all_languages.defaults.show_completions_on_input
        }),
        ("editor.formatOnType", |c| {
            c.project.all_languages.defaults.use_on_type_format
        }),
        ("git.blame.editorDecoration.enabled", |c| {
            c.git
                .as_ref()
                .and_then(|g| g.inline_blame.as_ref())
                .and_then(|b| b.enabled)
        }),
    ];
    for (key, setting) in switches {
        for value in [true, false] {
            let imported = vscode(&format!(r#"{{"{key}": {value}}}"#));
            assert_eq!(setting(&imported), Some(value), "{key}: {value}");
        }
    }
}

macro_rules! check {
    ($key:literal, $value:literal, $expected:expr, $setting:expr) => {
        let imported = vscode(&format!(r#"{{"{}": "{}"}}"#, $key, $value));
        let setting: fn(&SettingsContent) -> _ = $setting;
        assert_eq!(setting(&imported), Some($expected), "{}: {}", $key, $value);
    };
}

#[test]
fn vscode_choices_are_imported_into_their_settings() {
    check!(
        "editor.lineNumbers",
        "relative",
        settings_content::RelativeLineNumbers::Enabled,
        |c| c.editor.relative_line_numbers
    );
    check!(
        "editor.multiCursorModifier",
        "ctrlCmd",
        settings_content::MultiCursorModifier::CmdOrCtrl,
        |c| c.editor.multi_cursor_modifier
    );
    check!(
        "editor.multiCursorModifier",
        "alt",
        settings_content::MultiCursorModifier::Alt,
        |c| c.editor.multi_cursor_modifier
    );
    check!(
        "editor.find.seedSearchStringFromSelection",
        "always",
        settings_content::SeedQuerySetting::Always,
        |c| c.editor.seed_search_query_from_cursor
    );
    check!(
        "editor.find.seedSearchStringFromSelection",
        "selection",
        settings_content::SeedQuerySetting::Selection,
        |c| c.editor.seed_search_query_from_cursor
    );
    check!(
        "editor.find.seedSearchStringFromSelection",
        "never",
        settings_content::SeedQuerySetting::Never,
        |c| c.editor.seed_search_query_from_cursor
    );
    check!(
        "workbench.editor.tabActionLocation",
        "right",
        settings_content::ClosePosition::Right,
        |c| c.tabs.as_ref().and_then(|t| t.close_position)
    );
    check!(
        "workbench.editor.tabActionLocation",
        "left",
        settings_content::ClosePosition::Left,
        |c| c.tabs.as_ref().and_then(|t| t.close_position)
    );
}

#[test]
fn vscode_workspace_choices_are_imported_into_their_settings() {
    check!(
        "explorer.sortOrder",
        "default",
        settings_content::ProjectPanelSortMode::DirectoriesFirst,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
    );
    check!(
        "explorer.sortOrder",
        "mixed",
        settings_content::ProjectPanelSortMode::Mixed,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
    );
    check!(
        "explorer.sortOrder",
        "filesFirst",
        settings_content::ProjectPanelSortMode::FilesFirst,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_mode)
    );
    check!(
        "explorer.sortOrderLexicographicOptions",
        "default",
        settings_content::ProjectPanelSortOrder::Default,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
    );
    check!(
        "explorer.sortOrderLexicographicOptions",
        "upper",
        settings_content::ProjectPanelSortOrder::Upper,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
    );
    check!(
        "explorer.sortOrderLexicographicOptions",
        "lower",
        settings_content::ProjectPanelSortOrder::Lower,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
    );
    check!(
        "explorer.sortOrderLexicographicOptions",
        "unicode",
        settings_content::ProjectPanelSortOrder::Unicode,
        |c| c.project_panel.as_ref().and_then(|p| p.sort_order)
    );
    check!(
        "files.autoSave",
        "off",
        settings_content::AutosaveSetting::Off,
        |c| c.workspace.autosave
    );
    check!(
        "files.autoSave",
        "onFocusChange",
        settings_content::AutosaveSetting::OnFocusChange,
        |c| c.workspace.autosave
    );
    check!(
        "files.autoSave",
        "onWindowChange",
        settings_content::AutosaveSetting::OnWindowChange,
        |c| c.workspace.autosave
    );
    check!(
        "editor.renderWhitespace",
        "boundary",
        settings_content::ShowWhitespaceSetting::Boundary,
        |c| c.project.all_languages.defaults.show_whitespaces
    );
    check!(
        "editor.renderWhitespace",
        "trailing",
        settings_content::ShowWhitespaceSetting::Trailing,
        |c| c.project.all_languages.defaults.show_whitespaces
    );
    check!(
        "editor.renderWhitespace",
        "selection",
        settings_content::ShowWhitespaceSetting::Selection,
        |c| c.project.all_languages.defaults.show_whitespaces
    );
    check!(
        "editor.renderWhitespace",
        "all",
        settings_content::ShowWhitespaceSetting::All,
        |c| c.project.all_languages.defaults.show_whitespaces
    );
    check!(
        "editor.renderWhitespace",
        "none",
        settings_content::ShowWhitespaceSetting::None,
        |c| c.project.all_languages.defaults.show_whitespaces
    );
    check!(
        "editor.wordWrap",
        "on",
        settings_content::SoftWrap::EditorWidth,
        |c| c.project.all_languages.defaults.soft_wrap
    );
    check!(
        "editor.wordWrap",
        "wordWrapColumn",
        settings_content::SoftWrap::PreferLine,
        |c| c.project.all_languages.defaults.soft_wrap
    );
    check!(
        "editor.wordWrap",
        "bounded",
        settings_content::SoftWrap::Bounded,
        |c| c.project.all_languages.defaults.soft_wrap
    );
    check!(
        "editor.wordWrap",
        "off",
        settings_content::SoftWrap::None,
        |c| c.project.all_languages.defaults.soft_wrap
    );
}

#[test]
fn importing_selects_the_vscode_keymap() {
    {
        let imported = vscode("{}");
        assert_eq!(imported.base_keymap, Some(BaseKeymapContent::VSCode));
    }
    {
        let imported = VsCodeSettings::from_str("{}", VsCodeSettingsSource::Cursor)
            .expect("cursor settings parse")
            .settings_content();
        assert_eq!(imported.base_keymap, Some(BaseKeymapContent::VSCode));
    }
    {
        assert_eq!(VsCodeSettingsSource::VsCode.to_string(), "VS Code");
        assert_eq!(VsCodeSettingsSource::Cursor.to_string(), "Cursor");
    }
}

#[test]
fn invalid_vscode_settings_are_rejected() {
    {
        assert!(VsCodeSettings::from_str("{", VsCodeSettingsSource::VsCode).is_err());
    }
    {
        assert!(VsCodeSettings::from_str("[1, 2]", VsCodeSettingsSource::VsCode).is_err());
        assert!(VsCodeSettings::from_str("not json", VsCodeSettingsSource::Cursor).is_err());
    }
}

#[test]
fn the_quit_confirmation_is_imported() {
    {
        let imported = vscode(r#"{"window.confirmBeforeClose": "always"}"#);
        assert_eq!(imported.workspace.confirm_quit, Some(true));
    }
    {
        let imported = vscode(r#"{"window.confirmBeforeClose": "keyboardOnly"}"#);
        assert_eq!(imported.workspace.confirm_quit, Some(true));
    }
    {
        let imported = vscode(r#"{"window.confirmBeforeClose": "never"}"#);
        assert_eq!(imported.workspace.confirm_quit, Some(false));
    }
}

#[test]
fn window_behaviors_are_imported() {
    {
        let imported = vscode(r#"{"workbench.editor.focusRecentEditorAfterClose": true}"#);
        assert_eq!(
            imported.tabs.as_ref().and_then(|t| t.activate_on_close),
            Some(settings_content::ActivateOnClose::History)
        );
    }
    {
        let imported = vscode(r#"{"workbench.editor.focusRecentEditorAfterClose": false}"#);
        assert_eq!(
            imported.tabs.as_ref().and_then(|t| t.activate_on_close),
            Some(settings_content::ActivateOnClose::LeftNeighbour)
        );
    }
    {
        let imported = vscode(r#"{"window.nativeFullScreen": true}"#);
        assert_eq!(
            imported.workspace.fullscreen_mode,
            Some(settings_content::FullscreenMode::Native)
        );
    }
    {
        let imported = vscode(r#"{"window.nativeFullScreen": false}"#);
        assert_eq!(
            imported.workspace.fullscreen_mode,
            Some(settings_content::FullscreenMode::Simple)
        );
    }
    {
        let imported = vscode(r#"{"files.simpleDialog.enable": true}"#);
        assert_eq!(imported.workspace.use_system_path_prompts, Some(false));
    }
    {
        let imported = vscode(r#"{"files.simpleDialog.enable": false}"#);
        assert_eq!(imported.workspace.use_system_path_prompts, Some(true));
    }
    {
        let imported = vscode(r#"{"window.closeWhenEmpty": true}"#);
        assert_eq!(
            imported.workspace.when_closing_with_no_tabs,
            Some(settings_content::CloseWindowWhenNoItems::CloseWindow)
        );
    }
    {
        let imported = vscode(r#"{"window.closeWhenEmpty": false}"#);
        assert_eq!(
            imported.workspace.when_closing_with_no_tabs,
            Some(settings_content::CloseWindowWhenNoItems::KeepWindowOpen)
        );
    }
    {
        assert_eq!(
            vscode(r#"{"http.proxy": "http://localhost:8080"}"#)
                .proxy
                .as_deref(),
            Some("http://localhost:8080")
        );
    }
}

#[test]
fn indentation_and_rulers_are_imported() {
    {
        let imported = vscode(r#"{"editor.tabSize": 7, "editor.wordWrapColumn": 111}"#);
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
    {
        let imported = vscode(r#"{"editor.tabSize": 0}"#);
        assert_eq!(imported.project.all_languages.defaults.tab_size, None);
    }
    {
        let imported = vscode(r#"{"editor.insertSpaces": false}"#);
        assert_eq!(
            imported.project.all_languages.defaults.hard_tabs,
            Some(true)
        );
    }
    {
        let imported = vscode(r#"{"editor.insertSpaces": true}"#);
        assert_eq!(
            imported.project.all_languages.defaults.hard_tabs,
            Some(false)
        );
    }
    {
        let imported = vscode(r#"{"editor.rulers": [80, 120, "skip"]}"#);
        assert_eq!(
            imported.project.all_languages.defaults.wrap_guides,
            Some(vec![80, 120])
        );
    }
}

#[test]
fn fonts_are_imported() {
    {
        let imported =
            vscode(r#"{"editor.fontFamily": "Cascadia Code, 'Consolas', \"Courier New\""}"#);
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
    {
        let imported = vscode(r#"{"editor.fontFamily": "Menlo"}"#);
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
    {
        let imported = vscode(r#"{"editor.fontFamily": " , , "}"#);
        assert_eq!(imported.theme.buffer_font_family, None);
        assert_eq!(imported.theme.buffer_font_fallbacks, None);
    }
    {
        let imported = vscode(r#"{"editor.fontSize": 15.5, "editor.fontWeight": 600}"#);
        assert_eq!(
            imported.theme.buffer_font_size.as_ref().map(|s| s.0),
            Some(15.5)
        );
        assert_eq!(
            imported.theme.buffer_font_weight.as_ref().map(|w| w.0),
            Some(600.0)
        );
    }
    {
        let imported = vscode(r#"{"terminal.integrated.fontFamily": "JetBrains Mono, Menlo"}"#);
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
    {
        let imported = vscode(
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
    {
        let content = vscode(r#"{ "editor.fontFamily": "My 'Font" }"#);
        assert_eq!(
            content
                .theme
                .buffer_font_family
                .as_ref()
                .map(|f| f.0.as_ref()),
            Some("My Font")
        );
    }
}

#[test]
fn terminal_behaviors_are_imported() {
    {
        let imported = vscode(r#"{"terminal.integrated.cursorStyle": "block"}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(
            terminal.cursor_shape,
            Some(settings_content::CursorShapeContent::Block)
        );
    }
    {
        let imported = vscode(r#"{"terminal.integrated.cursorStyle": "line"}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(
            terminal.cursor_shape,
            Some(settings_content::CursorShapeContent::Bar)
        );
    }
    {
        let imported = vscode(r#"{"terminal.integrated.cursorStyle": "underline"}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(
            terminal.cursor_shape,
            Some(settings_content::CursorShapeContent::Underline)
        );
    }
    {
        let imported = vscode(r#"{"terminal.integrated.cursorBlinking": true}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(terminal.blinking, Some(settings_content::TerminalBlink::On));
    }
    {
        let imported = vscode(r#"{"terminal.integrated.cursorBlinking": false}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(
            terminal.blinking,
            Some(settings_content::TerminalBlink::Off)
        );
    }
    {
        let imported = vscode(r#"{"terminal.integrated.scrollback": 5000}"#);
        let terminal = imported.terminal.as_ref().expect("terminal settings");
        assert_eq!(terminal.max_scroll_history_lines, Some(5000));
    }
    {
        let (key, value) = if cfg!(target_os = "macos") {
            ("terminal.integrated.osxExec", "/bin/zsh")
        } else if cfg!(target_os = "windows") {
            ("terminal.integrated.windowsExec", "pwsh.exe")
        } else {
            ("terminal.integrated.linuxExec", "/bin/bash")
        };
        let imported = vscode(&format!(r#"{{"{key}": "{value}"}}"#));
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
    {
        let on = vscode(r#"{ "accessibility.signals.terminalBell": { "sound": "on" } }"#);
        assert_eq!(on.terminal.unwrap().bell, Some(TerminalBell::System));
        let off = vscode(r#"{ "accessibility.signals.terminalBell": { "sound": "off" } }"#);
        assert_eq!(off.terminal.unwrap().bell, Some(TerminalBell::Off));
    }
    {
        let content = vscode(
            r#"{
            "accessibility.signals.terminalBell": {},
            "terminal.integrated.enableBell": "both"
        }"#,
        );
        assert_eq!(content.terminal.unwrap().bell, Some(TerminalBell::System));
    }
}

#[test]
fn the_terminal_environment_drops_variable_substitutions() {
    {
        let content = if cfg!(target_os = "macos") {
            r#"{"terminal.integrated.env.osx": {"KEEP": "value", "DROP": "$HOME/x"}}"#
        } else if cfg!(target_os = "windows") {
            r#"{"terminal.integrated.env.windows": {"KEEP": "value", "DROP": "$HOME/x"}}"#
        } else {
            r#"{"terminal.integrated.env.linux": {"KEEP": "value", "DROP": "$HOME/x"}}"#
        };
        let imported = vscode(content);
        let env = imported
            .terminal
            .as_ref()
            .and_then(|t| t.project.env.as_ref())
            .expect("terminal env");
        assert_eq!(env.get("KEEP"), Some(&"value".to_string()));
        assert_eq!(env.get("DROP"), None);
    }
    {
        let key = platform_env_key();
        let content = vscode(&format!(
            r#"{{
            "terminal.integrated.env.{key}": {{
                "STR": "value",
                "NUM": 42,
                "FLOAT": 1.5,
                "BOOL": true,
                "NULL": null,
                "ARR": [1, 2],
                "OBJ": {{ "a": 1 }},
                "SUB": "$HOME/bin"
            }}
        }}"#
        ));
        let terminal = content.terminal.expect("terminal settings");
        let env = terminal.project.env.expect("env map");
        assert_eq!(env.get("STR").map(String::as_str), Some("value"));
        assert_eq!(env.get("NUM").map(String::as_str), Some("42"));
        assert_eq!(env.get("FLOAT").map(String::as_str), Some("1.5"));
        assert_eq!(env.get("BOOL").map(String::as_str), Some("true"));
        assert_eq!(env.get("NULL").map(String::as_str), Some("null"));
        assert_eq!(env.get("ARR").map(String::as_str), Some("[1,2]"));
        assert_eq!(env.get("OBJ").map(String::as_str), Some("{\"a\":1}"));
        assert!(!env.contains_key("SUB"));
    }
    {
        let key = platform_env_key();
        let content = vscode(&format!(
            r#"{{ "terminal.integrated.env.{key}": {{ "A": "$FOO", "B": "plain" }} }}"#
        ));
        let env = content.terminal.unwrap().project.env.unwrap();
        assert_eq!(env.len(), 1);
        assert_eq!(env.get("B").map(String::as_str), Some("plain"));
    }
    {
        let key = platform_env_key();
        let content = vscode(&format!(r#"{{ "terminal.integrated.env.{key}": {{}} }}"#));
        let env = content.terminal.expect("terminal").project.env;
        assert!(matches!(env, Some(map) if map.is_empty()));
    }
}

#[test]
fn tabs_and_previews_are_imported() {
    {
        let imported = vscode(
            r#"{"workbench.editor.limit.enabled": true, "workbench.editor.limit.value": 7}"#,
        );
        assert_eq!(imported.workspace.max_tabs, std::num::NonZeroUsize::new(7));
    }
    {
        let imported = vscode(
            r#"{"workbench.editor.limit.enabled": false, "workbench.editor.limit.value": 7}"#,
        );
        assert_eq!(imported.workspace.max_tabs, None);
    }
    {
        let imported = vscode(r#"{"workbench.editor.enablePreview": false}"#);
        let preview = imported.preview_tabs.expect("preview settings");
        assert_eq!(preview.enabled, Some(false));
        assert_eq!(preview.enable_preview_from_file_finder, None);
        assert_eq!(preview.enable_keep_preview_on_code_navigation, None);
    }
    {
        let imported = vscode(r#"{"workbench.editor.showTabs": "single"}"#);
        assert_eq!(imported.tab_bar.and_then(|t| t.show), Some(false));
    }
    {
        let imported = vscode(r#"{"workbench.editor.showTabs": "multiple"}"#);
        assert_eq!(imported.tab_bar.and_then(|t| t.show), Some(true));
    }
    {
        let imported = vscode(r#"{"workbench.editor.editorActionsLocation": "hidden"}"#);
        assert_eq!(
            imported.tab_bar.and_then(|t| t.show_tab_bar_buttons),
            Some(false)
        );
    }
    {
        let imported = vscode(r#"{"workbench.editor.editorActionsLocation": "default"}"#);
        assert_eq!(imported.tab_bar, None);
    }
}

#[test]
fn the_autosave_delay_is_imported() {
    {
        let imported = vscode(r#"{"files.autoSave": "afterDelay", "files.autoSaveDelay": 2500}"#);
        match imported.workspace.autosave {
            Some(settings_content::AutosaveSetting::AfterDelay { milliseconds }) => {
                assert_eq!(milliseconds.0, 2500);
            }
            other => panic!("expected after delay autosave, got {other:?}"),
        }
    }
    {
        let imported = vscode(r#"{"files.autoSave": "afterDelay"}"#);
        match imported.workspace.autosave {
            Some(settings_content::AutosaveSetting::AfterDelay { milliseconds }) => {
                assert_eq!(milliseconds.0, 1000);
            }
            other => panic!("expected after delay autosave, got {other:?}"),
        }
    }
}

#[test]
fn file_associations_and_package_managers_are_imported() {
    {
        let imported = vscode(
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
    {
        let imported = vscode(r#"{"files.associations": {"*.x": 1}}"#);
        assert_eq!(imported.project.all_languages.file_types, None);
    }
    {
        for manager in ["npm", "yarn", "bun", "pnpm"] {
            let content = format!(r#"{{"npm.packageManager": "{manager}"}}"#);
            let imported = vscode(&content);
            assert_eq!(
                imported.node.as_ref().and_then(|n| n.npm_path.as_deref()),
                Some(manager)
            );
        }
    }
    {
        let imported = vscode(r#"{"npm.packageManager": "unknown"}"#);
        assert_eq!(imported.node, None);
    }
}

#[test]
fn editor_behaviors_are_imported() {
    {
        let imported = vscode(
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
    {
        let imported = vscode(r#"{"editor.hover.hidingDelay": 450, "editor.hover.sticky": false}"#);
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
    {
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
            let imported = vscode(&content);
            assert_eq!(
                imported.project.all_languages.defaults.format_on_save,
                Some(expected)
            );
        }
    }
    {
        let imported = vscode(r#"{"editor.formatOnSave": false}"#);
        assert_eq!(
            imported.project.all_languages.defaults.format_on_save,
            Some(settings_content::FormatOnSave::Off)
        );
    }
    {
        for (value, expected) in [
            ("\\n", settings_content::LineEndingSetting::PreferLf),
            ("\\r\\n", settings_content::LineEndingSetting::PreferCrlf),
            ("auto", settings_content::LineEndingSetting::Detect),
        ] {
            let content = format!(r#"{{"files.eol": "{value}"}}"#);
            assert_eq!(
                vscode(&content).project.all_languages.defaults.line_ending,
                Some(expected)
            );
        }
    }
    {
        for (value, expected) in [
            ("languageDefined", true),
            ("quotes", true),
            ("brackets", true),
            ("never", false),
        ] {
            let content = format!(r#"{{"editor.autoSurround": "{value}"}}"#);
            assert_eq!(
                vscode(&content)
                    .project
                    .all_languages
                    .defaults
                    .use_auto_surround,
                Some(expected)
            );
        }
    }
    {
        let imported = vscode(r#"{"editor.semanticHighlighting.enabled": false}"#);
        assert_eq!(
            imported.project.all_languages.defaults.semantic_tokens,
            Some(settings_content::SemanticTokens::Off)
        );
    }
    {
        let imported = vscode(r#"{"editor.semanticHighlighting.enabled": true}"#);
        assert_eq!(
            imported.project.all_languages.defaults.semantic_tokens,
            Some(settings_content::SemanticTokens::Full)
        );
    }
}

#[test]
fn cursor_and_hint_behaviors_are_imported() {
    {
        let imported = vscode(
            r#"{
            "accessibility.dimUnfocused.enabled": true,
            "accessibility.dimUnfocused.opacity": 0.4
        }"#,
        );
        let modifiers = imported.workspace.active_pane_modifiers.expect("modifiers");
        assert_eq!(modifiers.inactive_opacity.map(|o| o.0), Some(0.4));
    }
    {
        let imported = vscode(r#"{"accessibility.dimUnfocused.opacity": 0.4}"#);
        assert_eq!(imported.workspace.active_pane_modifiers, None);
    }
    {
        for (value, expected) in [
            ("solid", false),
            ("blink", true),
            ("phase", true),
            ("expand", true),
            ("smooth", true),
        ] {
            let content = vscode(&format!(r#"{{ "editor.cursorBlinking": "{value}" }}"#));
            assert_eq!(content.editor.cursor_blink, Some(expected), "mode {value}");
        }
    }
    {
        let content = vscode(r#"{ "editor.cursorBlinking": "wobble" }"#);
        assert_eq!(content.editor.cursor_blink, None);
    }
    {
        for (value, expected) in [
            ("block", CursorShape::Block),
            ("block-outline", CursorShape::Hollow),
            ("line", CursorShape::Bar),
            ("line-thin", CursorShape::Bar),
            ("underline", CursorShape::Underline),
            ("underline-thin", CursorShape::Underline),
        ] {
            let content = vscode(&format!(r#"{{ "editor.cursorStyle": "{value}" }}"#));
            assert_eq!(content.editor.cursor_shape, Some(expected), "style {value}");
        }
    }
    {
        let content = vscode(r#"{ "editor.cursorStyle": "beam" }"#);
        assert_eq!(content.editor.cursor_shape, None);
    }
    {
        for (value, expected) in [
            ("gutter", CurrentLineHighlight::Gutter),
            ("line", CurrentLineHighlight::Line),
            ("all", CurrentLineHighlight::All),
        ] {
            let content = vscode(&format!(r#"{{ "editor.renderLineHighlight": "{value}" }}"#));
            assert_eq!(
                content.editor.current_line_highlight,
                Some(expected),
                "highlight {value}"
            );
        }
    }
    {
        assert_eq!(
            vscode(r#"{ "editor.parameterHints.enabled": true }"#)
                .editor
                .auto_signature_help,
            Some(true)
        );
        assert_eq!(
            vscode(r#"{ "editor.parameterHints.enabled": false }"#)
                .editor
                .auto_signature_help,
            Some(false)
        );
    }
    {
        let content = vscode(r#"{ "files.watcherInclude": ["src/**"] }"#);
        assert!(content.project.worktree.file_scan_inclusions.is_none());
    }
}

#[test]
fn window_titles_are_translated() {
    {
        let imported = vscode(
            r#"{"window.title": "${rootName} ${activeRepositoryBranchName} ${activeEditorMedium}"}"#,
        );
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some("${projectName} ${branch} ${relativePath}")
        );
    }
    {
        let imported = vscode(r#"{"window.title": "${projectName}${separator}${filePath}"}"#);
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some("${projectName}${separator}${filePath}")
        );
    }
    {
        let imported = vscode(r#"{"window.title": " ${activeFolderShort} "}"#);
        assert_eq!(imported.workspace.window_title_format, None);
    }
    {
        let imported = vscode(r#"{"window.title": "${activeFolderShort} — literal"}"#);
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some(" — literal")
        );
    }
    {
        let imported = vscode(r#"{"window.titleSeparator": " | "}"#);
        assert_eq!(
            imported.workspace.window_title_separator.as_deref(),
            Some(" | ")
        );
    }
    {
        let content = vscode(r#"{ "window.title": "prefix ${projectName" }"#);
        assert_eq!(
            content.workspace.window_title_format.as_deref(),
            Some("prefix ${projectName")
        );
    }
    {
        let content = vscode(r#"{ "window.title": "${unknownPlaceholder}" }"#);
        assert_eq!(content.workspace.window_title_format, None);
    }
    {
        // Non-ASCII text around and inside placeholders must not be sliced apart.
        let imported = vscode(
            r#"{"window.title": "проект 🎉 ${rootName} — ветка ${activeRepositoryBranchName} 🎉"}"#,
        );
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some("проект 🎉 ${projectName} — ветка ${branch} 🎉")
        );
    }
    {
        let imported = vscode(r#"{"window.title": "🎉ключ${неизвестно}🎉 ${projectName}"}"#);
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some("🎉ключ🎉 ${projectName}")
        );
    }
    {
        let imported = vscode(r#"{"window.title": "🎉 ${projectName"}"#);
        assert_eq!(
            imported.workspace.window_title_format.as_deref(),
            Some("🎉 ${projectName")
        );
    }
}
