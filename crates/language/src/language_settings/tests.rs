use super::*;
use gpui::TestAppContext;
use settings::{LocalSettingsKind, LocalSettingsPath, WorktreeId};
use util::rel_path::rel_path;

#[gpui::test]
fn test_file_types_preserves_valid_patterns(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut store = SettingsStore::new(cx, &settings::default_settings());
        store.register_setting::<AllLanguageSettings>();

        for patterns in [
            vec!["*.rs", "[", "config.*"],
            vec!["[", "{"],
            vec![],
            vec!["*.rs", "config.*"],
        ] {
            store
                .set_user_settings(
                    &serde_json::json!({
                        "file_types": {
                            "Python": ["*.py"],
                            "Rust": patterns,
                        },
                    })
                    .to_string(),
                    cx,
                )
                .result()
                .unwrap();

            let settings = store.get::<AllLanguageSettings>(None);
            let (matcher, sources) = settings.file_types.get("Rust").unwrap();
            assert_eq!(sources, &patterns);
            assert_eq!(matcher.is_match("main.rs"), patterns.contains(&"*.rs"));
            assert_eq!(
                matcher.is_match("config.custom"),
                patterns.contains(&"config.*")
            );
            assert!(!matcher.is_match("main.py"));
            assert!(!matcher.is_match("unrelated.txt"));
            assert!(!matcher.is_match("["));
            assert!(!matcher.is_match("{"));
            assert_eq!(matcher.is_empty(), !patterns.contains(&"*.rs"));

            let (matcher, sources) = settings.file_types.get("Python").unwrap();
            assert_eq!(sources, &["*.py"]);
            assert!(matcher.is_match("main.py"));
            assert!(!matcher.is_match("main.rs"));
            assert!(!matcher.is_match("config.custom"));
        }
    });
}

#[test]
fn test_resolve_language_servers() {
    fn language_server_names(names: &[&str]) -> Vec<LanguageServerName> {
        names
            .iter()
            .copied()
            .map(|name| LanguageServerName(name.to_string().into()))
            .collect::<Vec<_>>()
    }

    let available_language_servers =
        language_server_names(&["other-server", "biome", "deno", "eslint", "tailwind"]);

    // A value of just `["..."]` is the same as taking all of the available language servers.
    assert_eq!(
        LanguageSettings::resolve_language_servers(
            &[REST_OF_LANGUAGE_SERVERS.into()],
            &available_language_servers,
        ),
        available_language_servers
    );

    // Referencing one of the available language servers will change its order.
    assert_eq!(
        LanguageSettings::resolve_language_servers(
            &[
                "biome".into(),
                REST_OF_LANGUAGE_SERVERS.into(),
                "deno".into()
            ],
            &available_language_servers
        ),
        language_server_names(&["biome", "other-server", "eslint", "tailwind", "deno",])
    );

    // Negating an available language server removes it from the list.
    assert_eq!(
        LanguageSettings::resolve_language_servers(
            &[
                "deno".into(),
                "!other-server".into(),
                "!biome".into(),
                REST_OF_LANGUAGE_SERVERS.into()
            ],
            &available_language_servers
        ),
        language_server_names(&["deno", "eslint", "tailwind"])
    );

    // Adding a language server not in the list of available language servers adds it to the list.
    assert_eq!(
        LanguageSettings::resolve_language_servers(
            &[
                "my-cool-language-server".into(),
                REST_OF_LANGUAGE_SERVERS.into()
            ],
            &available_language_servers
        ),
        language_server_names(&[
            "my-cool-language-server",
            "other-server",
            "biome",
            "deno",
            "eslint",
            "tailwind",
        ])
    );
}

#[gpui::test]
#[expect(clippy::too_many_lines, reason = "Has to be split")]
fn test_language_servers_across_settings_files(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut store = SettingsStore::new(cx, &settings::default_settings());
        store.register_setting::<AllLanguageSettings>();

        let worktree_id = WorktreeId::from_usize(1);
        let root = LocalSettingsPath::InWorktree(rel_path("root").into());
        let subdir = LocalSettingsPath::InWorktree(rel_path("root/subdir").into());
        let root_location = Some(SettingsLocation {
            worktree_id,
            path: rel_path("root/a.ts"),
        });
        let subdir_location = Some(SettingsLocation {
            worktree_id,
            path: rel_path("root/subdir/b.ts"),
        });

        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["svelte-language-server", "server-a", "server-b", "eslint"]),
            "default settings should start Svelte with its language server ahead of the other servers"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "server-b", "eslint"]),
        );

        store
            .set_user_settings(r#"{"language_servers": ["!server-b", "..."]}"#, cx)
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["svelte-language-server", "server-a", "server-b", "eslint"]),
            "the per-language list should fully replace the user's global list"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "eslint"]),
            "user's global disable should apply to languages without their own list"
        );

        store
            .set_local_settings(
                worktree_id,
                root.clone(),
                LocalSettingsKind::Settings,
                Some(r#"{"language_servers": ["..."]}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "server-b", "eslint"]),
            "project settings enabling all servers should undo the user's global disable (#61524)"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "eslint"]),
            "user's global disable should still apply outside of the project"
        );

        store
            .set_local_settings(
                worktree_id,
                root.clone(),
                LocalSettingsKind::Settings,
                Some(r#"{"language_servers": ["!eslint", "..."]}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "server-b"]),
            "project's global list should replace the user's global list"
        );
        assert_eq!(
            resolved_language_servers(&store, root_location, "Svelte"),
            servers(&["svelte-language-server", "server-a", "server-b", "eslint"]),
            "the per-language list should fully replace the project's global list"
        );

        store
            .set_local_settings(
                worktree_id,
                subdir.clone(),
                LocalSettingsKind::Settings,
                Some(r#"{"language_servers": ["..."]}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, subdir_location, "Rust"),
            servers(&["server-a", "server-b", "eslint"]),
            "nested project settings should replace the outer global list"
        );
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "server-b"]),
        );
        store
            .set_local_settings(worktree_id, subdir, LocalSettingsKind::Settings, None, cx)
            .unwrap();

        store
            .set_local_settings(
                worktree_id,
                root.clone(),
                LocalSettingsKind::Settings,
                Some(
                    r#"{"languages": {"Svelte": {"language_servers": ["server-b", "..."]}}}"#,
                ),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "Svelte"),
            servers(&["server-b", "server-a", "eslint"]),
            "project's per-language configuration should override the user's global disable"
        );
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "eslint"]),
            "user's global disable should still apply to other languages"
        );

        store
            .set_user_settings(
                r#"{
                        "language_servers": ["!server-b", "..."],
                        "languages": {"Svelte": {"language_servers": ["server-b", "..."]}}
                    }"#,
                cx,
            )
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["server-b", "server-a", "eslint"]),
            "per-language configuration should win over a global disable from the same file"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "eslint"]),
        );

        store
            .set_local_settings(
                worktree_id,
                root.clone(),
                LocalSettingsKind::Settings,
                Some(r#"{"language_servers": ["!server-b", "..."]}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "Svelte"),
            servers(&["server-b", "server-a", "eslint"]),
            "user's per-language list should win over the project's global disable"
        );
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "eslint"]),
            "project's global disable should still apply to languages without their own list"
        );

        store
            .set_user_settings(
                r#"{"languages": {"JavaScript": {"language_servers": ["!server-b", "..."]}}}"#,
                cx,
            )
            .result()
            .unwrap();
        store
            .set_local_settings(
                worktree_id,
                root,
                LocalSettingsKind::Settings,
                Some(r#"{"languages": {"JavaScript": {"language_servers": ["..."]}}}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "JavaScript"),
            servers(&["server-a", "server-b", "eslint"]),
            "project's per-language list should re-enable a server disabled by the user (#61524)"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "JavaScript"),
            servers(&["server-a", "eslint"]),
            "user's per-language disable should still apply outside of the project"
        );
    });
}

#[gpui::test]
fn test_language_servers_combined_restrictions(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut store = SettingsStore::new(cx, &settings::default_settings());
        store.register_setting::<AllLanguageSettings>();

        let worktree_id = WorktreeId::from_usize(1);
        let root = LocalSettingsPath::InWorktree(rel_path("root").into());
        let root_location = Some(SettingsLocation {
            worktree_id,
            path: rel_path("root/a.ts"),
        });

        store
            .set_user_settings(r#"{"language_servers": ["!server-b", "..."]}"#, cx)
            .result()
            .unwrap();
        store
            .set_local_settings(
                worktree_id,
                root,
                LocalSettingsKind::Settings,
                Some(r#"{"language_servers": ["!eslint", "..."]}"#),
                cx,
            )
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, root_location, "Rust"),
            servers(&["server-a", "server-b"]),
            "global lists replace wholesale: disables from different files must not accumulate"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "eslint"]),
            "user's own disable should still apply outside of the project"
        );
        assert_eq!(
            resolved_language_servers(&store, root_location, "Svelte"),
            servers(&["svelte-language-server", "server-a", "server-b", "eslint"]),
            "a language with its own list should ignore global lists from every file"
        );

        store
            .set_user_settings(r#"{"language_servers": ["...", "!server-b"]}"#, cx)
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "eslint"]),
            "the position of a disabled entry relative to '...' should not matter"
        );

        store
            .set_user_settings(r#"{"language_servers": ["eslint", "..."]}"#, cx)
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["eslint", "server-a", "server-b"]),
            "the position of '...' should determine the priority order of enabled servers"
        );

        store
            .set_user_settings(r#"{"language_servers": ["eslint"]}"#, cx)
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["eslint"]),
            "a global list without '...' should be exhaustive for languages without their own list"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["svelte-language-server", "server-a", "server-b", "eslint"]),
            "a global list, exhaustive or not, never applies to languages with their own list"
        );

        store
            .set_user_settings(
                r#"{
                        "language_servers": ["!eslint", "..."],
                        "languages": {"Svelte": {"language_servers": ["server-b", "..."]}}
                    }"#,
                cx,
            )
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["server-b", "server-a", "eslint"]),
            "authoring a per-language list opts the language out of the global list entirely"
        );
        assert_eq!(
            resolved_language_servers(&store, None, "Rust"),
            servers(&["server-a", "server-b"]),
        );

        store
            .set_user_settings(
                r#"{"languages": {"Svelte": {"language_servers": ["!svelte-language-server", "..."]}}}"#,
                cx,
            )
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["server-a", "server-b", "eslint"]),
            "a per-language disable should win over the shipped explicit enable"
        );
        store
            .set_user_settings(
                r#"{"languages": {"Svelte": {"language_servers": ["!server-b", "..."]}}}"#,
                cx,
            )
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["server-a", "eslint"]),
            "a per-language list replaces the shipped one, dropping its explicit enable"
        );

        store
            .set_user_settings(
                r#"{"languages": {"Svelte": {"language_servers": ["eslint"]}}}"#,
                cx,
            )
            .result()
            .unwrap();
        assert_eq!(
            resolved_language_servers(&store, None, "Svelte"),
            servers(&["eslint"]),
            "an exhaustive per-language list should pin exactly the listed servers"
        );
    });
}

macro_rules! resolve_language_server_cases {
    ($($name:ident: [$($configured:expr),*], $available:expr => $expected:expr;)*) => {
        $(
            #[test]
            fn $name() {
                let configured: Vec<ConfiguredLanguageServer> =
                    vec![$($configured.into()),*];
                assert_eq!(
                    LanguageSettings::resolve_language_servers(
                        &configured,
                        &servers(&$available)
                    ),
                    servers(&$expected)
                );
            }
        )*
    };
}

resolve_language_server_cases! {
    resolve_no_configured_servers_yields_nothing:
        [], ["a", "b"] => [];
    resolve_ellipsis_with_no_available_servers_yields_nothing:
        ["..."], [] => [];
    resolve_ellipsis_alone_keeps_available_order:
        ["..."], ["a", "b", "c"] => ["a", "b", "c"];
    resolve_enabled_before_ellipsis_moves_to_front:
        ["b", "..."], ["a", "b", "c"] => ["b", "a", "c"];
    resolve_enabled_after_ellipsis_appends:
        ["...", "b"], ["a", "b", "c"] => ["a", "c", "b"];
    resolve_enabled_list_without_ellipsis_is_exhaustive:
        ["b"], ["a", "b", "c"] => ["b"];
    resolve_disabled_list_without_ellipsis_removes_matches:
        ["!b"], ["a", "b", "c"] => [];
    resolve_disabled_with_ellipsis_removes_server:
        ["!b", "..."], ["a", "b", "c"] => ["a", "c"];
    resolve_disabling_unknown_server_has_no_effect:
        ["!missing", "..."], ["a", "b"] => ["a", "b"];
    resolve_duplicate_enabled_servers_keep_both:
        ["a", "a"], ["a", "b"] => ["a", "a"];
    resolve_server_both_enabled_and_disabled_remains_enabled:
        ["a", "!a"], ["a", "b"] => ["a"];
    resolve_ellipsis_excludes_explicit_and_disabled_servers:
        ["...", "a", "!b"], ["a", "b", "c"] => ["c", "a"];
    resolve_disabled_then_enabled_preserves_enabled:
        ["!a", "b"], ["a", "b", "c"] => ["b"];
    resolve_both_enabled_and_disabled_with_ellipsis:
        ["c", "!c", "..."], ["a", "b", "c"] => ["c", "a", "b"];
    resolve_repeated_ellipsis_repeats_remaining_servers:
        ["...", "..."], ["a", "b"] => ["a", "b", "a", "b"];
    resolve_duplicate_available_servers_are_kept:
        ["!c", "..."], ["a", "a"] => ["a", "a"];
    resolve_configured_name_is_not_trimmed:
        [" a "], ["a"] => [" a "];
    resolve_literal_star_is_not_a_glob:
        ["a*"], ["a", "ab"] => ["a*"];
    resolve_empty_ellipsis_and_available:
        ["..."], [] => [];
    resolve_order_of_multiple_enabled_with_ellipsis_in_middle:
        ["c", "a", "...", "b"], ["a", "b", "c", "d"] => ["c", "a", "d", "b"];
}

#[test]
fn inlay_hint_kinds_include_all_enabled_kinds() {
    let settings = InlayHintSettings {
        enabled: true,
        show_value_hints: true,
        show_type_hints: true,
        show_parameter_hints: true,
        show_other_hints: true,
        show_background: false,
        edit_debounce_ms: 0,
        scroll_debounce_ms: 0,
        toggle_on_modifiers_press: None,
    };
    let kinds = settings.enabled_inlay_hint_kinds();
    assert_eq!(kinds.len(), 3);
    assert!(kinds.contains(&Some(InlayHintKind::Type)));
    assert!(kinds.contains(&Some(InlayHintKind::Parameter)));
    assert!(kinds.contains(&None));
}

#[test]
fn inlay_hint_kinds_respect_each_visibility_switch() {
    let base = InlayHintSettings {
        enabled: true,
        show_value_hints: true,
        show_type_hints: false,
        show_parameter_hints: false,
        show_other_hints: false,
        show_background: false,
        edit_debounce_ms: 0,
        scroll_debounce_ms: 0,
        toggle_on_modifiers_press: None,
    };
    assert!(base.enabled_inlay_hint_kinds().is_empty());

    let types = InlayHintSettings {
        show_type_hints: true,
        ..base
    };
    assert_eq!(
        types.enabled_inlay_hint_kinds(),
        HashSet::from_iter([Some(InlayHintKind::Type)])
    );

    let parameters = InlayHintSettings {
        show_parameter_hints: true,
        ..base
    };
    assert_eq!(
        parameters.enabled_inlay_hint_kinds(),
        HashSet::from_iter([Some(InlayHintKind::Parameter)])
    );

    let others = InlayHintSettings {
        show_other_hints: true,
        ..base
    };
    assert_eq!(
        others.enabled_inlay_hint_kinds(),
        HashSet::from_iter([None])
    );
}

fn indent_guide_settings(
    coloring: settings::IndentGuideColoring,
    line: u32,
    active: u32,
) -> IndentGuideSettings {
    IndentGuideSettings {
        enabled: true,
        line_width: line,
        active_line_width: active,
        coloring,
        background_coloring: settings::IndentGuideBackgroundColoring::Disabled,
    }
}

#[test]
fn indent_guide_visible_width_is_none_when_coloring_disabled() {
    let settings = indent_guide_settings(settings::IndentGuideColoring::Disabled, 2, 5);
    assert_eq!(settings.visible_line_width(false), None);
    assert_eq!(settings.visible_line_width(true), None);
}

#[test]
fn indent_guide_visible_width_clamps_to_bounds() {
    let settings = indent_guide_settings(settings::IndentGuideColoring::Fixed, 0, 99);
    assert_eq!(settings.visible_line_width(false), Some(1));
    assert_eq!(settings.visible_line_width(true), Some(10));
}

#[test]
fn indent_guide_visible_width_selects_active_and_inactive_widths() {
    let settings = indent_guide_settings(settings::IndentGuideColoring::IndentAware, 3, 7);
    assert_eq!(settings.visible_line_width(false), Some(3));
    assert_eq!(settings.visible_line_width(true), Some(7));
}

fn default_language_settings(cx: &mut gpui::TestAppContext) -> LanguageSettings {
    cx.update(|cx| {
        let mut store = SettingsStore::new(cx, &settings::default_settings());
        store.register_setting::<AllLanguageSettings>();
        let mut settings = store
            .get::<AllLanguageSettings>(None)
            .defaults
            .as_ref()
            .clone();
        settings.tab_size = NonZeroU32::new(4).unwrap();
        settings.hard_tabs = false;
        settings.preferred_line_length = 80;
        settings.ensure_final_newline_on_save = true;
        settings.show_whitespaces = ShowWhitespaceSetting::None;
        settings.auto_indent = AutoIndentMode::SyntaxAware;
        settings
    })
}

macro_rules! modeline_merge_cases {
    ($($name:ident: $settings:ident @ |($modeline:expr)| $check:block)*) => {
        $(
            #[gpui::test]
            fn $name(cx: &mut TestAppContext) {
                let mut $settings = default_language_settings(cx);
                merge_with_modeline(&mut $settings, &$modeline);
                $check
            }
        )*
    };
}

modeline_merge_cases! {
    modeline_tab_size_overrides_default: settings @ |(crate::ModelineSettings {
        tab_size: NonZeroU32::new(2),
        ..Default::default()
    })| {
        assert_eq!(settings.tab_size, NonZeroU32::new(2).unwrap());
    }
    modeline_hard_tabs_true_overrides_default: settings @ |(crate::ModelineSettings {
        hard_tabs: Some(true),
        ..Default::default()
    })| {
        assert!(settings.hard_tabs);
    }
    modeline_hard_tabs_false_overrides_default: settings @ |(crate::ModelineSettings {
        hard_tabs: Some(false),
        ..Default::default()
    })| {
        assert!(!settings.hard_tabs);
    }
    modeline_preferred_line_length_overrides_default: settings @ |(crate::ModelineSettings {
        preferred_line_length: NonZeroU32::new(120),
        ..Default::default()
    })| {
        assert_eq!(settings.preferred_line_length, 120);
    }
    modeline_auto_indent_true_maps_to_syntax_aware: settings @ |(crate::ModelineSettings {
        auto_indent: Some(true),
        ..Default::default()
    })| {
        assert_eq!(settings.auto_indent, AutoIndentMode::SyntaxAware);
    }
    modeline_auto_indent_false_maps_to_none: settings @ |(crate::ModelineSettings {
        auto_indent: Some(false),
        ..Default::default()
    })| {
        assert_eq!(settings.auto_indent, AutoIndentMode::None);
    }
    modeline_trailing_whitespace_true_maps_to_trailing: settings @ |(crate::ModelineSettings {
        show_trailing_whitespace: Some(true),
        ..Default::default()
    })| {
        assert_eq!(settings.show_whitespaces, ShowWhitespaceSetting::Trailing);
    }
    modeline_trailing_whitespace_false_maps_to_none: settings @ |(crate::ModelineSettings {
        show_trailing_whitespace: Some(false),
        ..Default::default()
    })| {
        assert_eq!(settings.show_whitespaces, ShowWhitespaceSetting::None);
    }
    modeline_final_newline_true_overrides_default: settings @ |(crate::ModelineSettings {
        ensure_final_newline: Some(true),
        ..Default::default()
    })| {
        assert!(settings.ensure_final_newline_on_save);
    }
    modeline_final_newline_false_overrides_default: settings @ |(crate::ModelineSettings {
        ensure_final_newline: Some(false),
        ..Default::default()
    })| {
        assert!(!settings.ensure_final_newline_on_save);
    }
    modeline_multiple_fields_merge_together: settings @ |(crate::ModelineSettings {
        tab_size: NonZeroU32::new(8),
        hard_tabs: Some(true),
        preferred_line_length: NonZeroU32::new(100),
        auto_indent: Some(false),
        show_trailing_whitespace: Some(true),
        ensure_final_newline: Some(false),
        ..Default::default()
    })| {
        assert_eq!(settings.tab_size, NonZeroU32::new(8).unwrap());
        assert!(settings.hard_tabs);
        assert_eq!(settings.preferred_line_length, 100);
        assert_eq!(settings.auto_indent, AutoIndentMode::None);
        assert_eq!(settings.show_whitespaces, ShowWhitespaceSetting::Trailing);
        assert!(!settings.ensure_final_newline_on_save);
    }
    modeline_absent_fields_leave_settings_untouched: settings @ |(crate::ModelineSettings::default())| {
        assert_eq!(settings.tab_size, NonZeroU32::new(4).unwrap());
        assert!(!settings.hard_tabs);
        assert_eq!(settings.preferred_line_length, 80);
        assert_eq!(settings.auto_indent, AutoIndentMode::SyntaxAware);
        assert_eq!(settings.show_whitespaces, ShowWhitespaceSetting::None);
        assert!(settings.ensure_final_newline_on_save);
    }
}

#[test]
fn resolve_language_servers_keeps_enabled_server_names_as_configured() {
    let configured: Vec<ConfiguredLanguageServer> = vec!["  server  ".into()];
    let resolved = LanguageSettings::resolve_language_servers(&configured, &[]);
    assert_eq!(resolved, servers(&["  server  "]));
}

#[test]
fn resolve_language_servers_single_ellipsis_matches_available_list_exactly() {
    let available = servers(&["z", "y", "x"]);
    let configured: Vec<ConfiguredLanguageServer> = vec!["...".into()];
    assert_eq!(
        LanguageSettings::resolve_language_servers(&configured, &available),
        available
    );
}

#[test]
fn resolve_language_servers_disabled_only_matches_no_servers() {
    let available = servers(&["a", "b"]);
    let configured: Vec<ConfiguredLanguageServer> = vec!["!a".into(), "!b".into()];
    assert!(LanguageSettings::resolve_language_servers(&configured, &available).is_empty());
}

#[test]
fn resolve_language_servers_moves_explicit_server_ahead_of_available() {
    let available = servers(&["a", "b", "c"]);
    let configured: Vec<ConfiguredLanguageServer> = vec!["c".into(), "...".into()];
    assert_eq!(
        LanguageSettings::resolve_language_servers(&configured, &available),
        servers(&["c", "a", "b"])
    );
}

#[test]
fn resolve_language_servers_exhaustive_explicit_list_ignores_rest() {
    let available = servers(&["a", "b", "c"]);
    let configured: Vec<ConfiguredLanguageServer> = vec!["c".into(), "a".into()];
    assert_eq!(
        LanguageSettings::resolve_language_servers(&configured, &available),
        servers(&["c", "a"]),
        "without an ellipsis the configured servers are the entire list"
    );
}

fn servers(names: &[&str]) -> Vec<LanguageServerName> {
    names
        .iter()
        .map(|name| LanguageServerName(name.to_string().into()))
        .collect::<Vec<_>>()
}

fn resolved_language_servers(
    store: &SettingsStore,
    location: Option<SettingsLocation>,
    language: &str,
) -> Vec<LanguageServerName> {
    let all_settings = store.get::<AllLanguageSettings>(location);
    let language_settings = all_settings
        .languages
        .get(&LanguageName::new(language))
        .unwrap_or(&all_settings.defaults);
    language_settings.customized_language_servers(&servers(&["server-a", "server-b", "eslint"]))
}
