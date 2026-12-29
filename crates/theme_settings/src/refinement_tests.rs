use gpui::{FontStyle, FontWeight, Hsla};
use settings::{
    self, AccentContent, FontStyleContent, FontWeightContent, PlayerColorContent,
    WindowBackgroundContent,
};
use theme::PlayerColors;

use crate::{
    HighlightStyleContent, ThemeContent, ThemeFamilyContent, ThemeStyleContent,
    merge_accent_colors, merge_player_colors, refine_theme, refine_theme_family,
    status_colors_refinement, syntax_overrides, theme_colors_refinement,
};

/// Gives every listed field a color of its own and checks that each one arrives
/// in the field of the same name.
macro_rules! assert_every_field_is_read {
    ($content:ty, $refine:expr, [$($field:ident,)*]) => {{
        let mut content = <$content>::default();
        let mut index = 0u32;
        $(
            index += 1;
            content.$field = Some(format!("#{index:06x}").into());
        )*
        let refinement = $refine(&content);
        let mut index = 0u32;
        $(
            index += 1;
            assert_eq!(
                refinement.$field,
                theme::try_parse_color(&format!("#{index:06x}")).ok(),
                stringify!($field)
            );
        )*
    }};
}

#[test]
fn every_status_color_of_a_theme_is_read() {
    assert_every_field_is_read!(
        settings::StatusColorsContent,
        status_colors_refinement,
        [
            conflict,
            conflict_background,
            conflict_border,
            created,
            created_background,
            created_border,
            deleted,
            deleted_background,
            deleted_border,
            error,
            error_background,
            error_border,
            hidden,
            hidden_background,
            hidden_border,
            hint,
            hint_background,
            hint_border,
            ignored,
            ignored_background,
            ignored_border,
            info,
            info_background,
            info_border,
            modified,
            modified_background,
            modified_border,
            predictive,
            predictive_background,
            predictive_border,
            renamed,
            renamed_background,
            renamed_border,
            success,
            success_background,
            success_border,
            unreachable,
            unreachable_background,
            unreachable_border,
            warning,
            warning_background,
            warning_border,
        ]
    );
}

#[test]
fn every_theme_color_is_read() {
    let refine = |content: &settings::ThemeColorsContent| {
        theme_colors_refinement(content, &empty_status_refinement(), false)
    };
    assert_every_field_is_read!(
        settings::ThemeColorsContent,
        refine,
        [
            border,
            border_variant,
            border_focused,
            elevated_surface_background,
            surface_background,
            background,
            element_background,
            element_hover,
            element_selected,
            element_disabled,
            text,
            text_muted,
            text_accent,
            icon,
            icon_accent,
            status_bar_background,
            title_bar_background,
            toolbar_background,
            tab_bar_background,
            panel_background,
            scrollbar_track_background,
            editor_foreground,
            editor_code_lens_foreground,
            editor_background,
            editor_line_number,
            editor_diff_hunk_added_background,
            terminal_foreground,
            version_control_added,
            link_text_hover,
        ]
    );
}

fn empty_status_refinement() -> theme::StatusColorsRefinement {
    status_colors_refinement(&settings::StatusColorsContent::default())
}

#[test]
fn status_colors_refinement_ignores_invalid_colors() {
    let content = settings::StatusColorsContent {
        conflict: Some("invalid".into()),
        created: Some("#xyz".into()),
        error: Some(String::new().into()),
        warning: Some("#12345".into()),
        ..Default::default()
    };
    let refinement = status_colors_refinement(&content);
    assert_eq!(refinement.conflict, None);
    assert_eq!(refinement.created, None);
    assert_eq!(refinement.error, None);
    assert_eq!(refinement.warning, None);
}

#[test]
fn theme_colors_refinement_ignores_invalid_colors() {
    let content = settings::ThemeColorsContent {
        border: Some("bad".into()),
        background: Some("#12".into()),
        text: Some("rgb(0,0,0)".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), true);
    assert_eq!(refinement.border, None);
    assert_eq!(refinement.background, None);
    assert_eq!(refinement.text, None);
}

#[test]
fn deprecated_scrollbar_thumb_background_is_used_when_new_key_is_missing() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        deprecated_scrollbar_thumb_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_background,
        Some(theme::try_parse_color("#112233").unwrap())
    );
}

#[test]
fn new_scrollbar_thumb_background_wins_over_deprecated_key() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        deprecated_scrollbar_thumb_background: Some("#112233".into()),
        scrollbar_thumb_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_background,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn active_scrollbar_thumb_falls_back_to_thumb_background() {
    let content = settings::ThemeColorsContent {
        scrollbar_thumb_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_active_background,
        Some(theme::try_parse_color("#112233").unwrap())
    );
}

#[test]
fn active_scrollbar_thumb_explicit_color_wins() {
    let content = settings::ThemeColorsContent {
        scrollbar_thumb_background: Some("#112233".into()),
        scrollbar_thumb_active_background: Some("#aabbcc".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.scrollbar_thumb_active_background,
        Some(theme::try_parse_color("#aabbcc").unwrap())
    );
}

#[test]
fn active_search_match_falls_back_to_search_match_background() {
    let content = settings::ThemeColorsContent {
        search_match_background: Some("#224466".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.search_active_match_background,
        Some(theme::try_parse_color("#224466").unwrap())
    );
}

#[test]
fn pane_group_border_falls_back_to_border() {
    let content = settings::ThemeColorsContent {
        border: Some("#334455".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.pane_group_border,
        Some(theme::try_parse_color("#334455").unwrap())
    );
}

#[test]
fn document_highlight_bracket_falls_back_to_read_background() {
    let content = settings::ThemeColorsContent {
        editor_document_highlight_read_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.editor_document_highlight_bracket_background,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn panel_overlay_background_falls_back_to_opaque_panel_background() {
    let content = settings::ThemeColorsContent {
        panel_background: Some("#11223380".into()),
        ..Default::default()
    };
    let parsed = theme::try_parse_color("#11223380").unwrap();
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.panel_overlay_background,
        Some(Hsla { a: 1.0, ..parsed })
    );
}

#[test]
fn panel_overlay_hover_blends_panel_background_and_element_hover() {
    let content = settings::ThemeColorsContent {
        panel_background: Some("#112233".into()),
        element_hover: Some("#ffffff40".into()),
        ..Default::default()
    };
    let panel = theme::try_parse_color("#112233").unwrap();
    let hover = theme::try_parse_color("#ffffff40").unwrap();
    let expected = Hsla {
        a: 1.0,
        ..panel.blend(hover)
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(refinement.panel_overlay_hover, Some(expected));
}

#[test]
fn version_control_added_and_deleted_fall_back_to_status_colors() {
    let mut status = settings::StatusColorsContent::default();
    status.created = Some("#00aa00".into());
    status.deleted = Some("#aa0000".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_added,
        Some(theme::try_parse_color("#00aa00").unwrap())
    );
    assert_eq!(
        refinement.version_control_deleted,
        Some(theme::try_parse_color("#aa0000").unwrap())
    );
}

#[test]
fn version_control_modified_and_renamed_fall_back_to_modified_status() {
    let mut status = settings::StatusColorsContent::default();
    status.modified = Some("#ccaa00".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_modified,
        Some(theme::try_parse_color("#ccaa00").unwrap())
    );
    assert_eq!(
        refinement.version_control_renamed,
        Some(theme::try_parse_color("#ccaa00").unwrap())
    );
}

#[test]
fn version_control_conflict_and_ignored_fall_back_to_ignored_status() {
    let mut status = settings::StatusColorsContent::default();
    status.ignored = Some("#777777".into());
    let status_refinement = status_colors_refinement(&status);
    let refinement = theme_colors_refinement(
        &settings::ThemeColorsContent::default(),
        &status_refinement,
        false,
    );
    assert_eq!(
        refinement.version_control_conflict,
        Some(theme::try_parse_color("#777777").unwrap())
    );
    assert_eq!(
        refinement.version_control_ignored,
        Some(theme::try_parse_color("#777777").unwrap())
    );
}

#[test]
fn deprecated_conflict_marker_backgrounds_are_used_when_new_keys_are_missing() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        version_control_conflict_ours_background: Some("#112233".into()),
        version_control_conflict_theirs_background: Some("#445566".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.version_control_conflict_marker_ours,
        Some(theme::try_parse_color("#112233").unwrap())
    );
    assert_eq!(
        refinement.version_control_conflict_marker_theirs,
        Some(theme::try_parse_color("#445566").unwrap())
    );
}

#[test]
fn new_conflict_marker_colors_win_over_deprecated_ones() {
    #[allow(deprecated)]
    let content = settings::ThemeColorsContent {
        version_control_conflict_marker_ours: Some("#aa0000".into()),
        version_control_conflict_ours_background: Some("#112233".into()),
        ..Default::default()
    };
    let refinement = theme_colors_refinement(&content, &empty_status_refinement(), false);
    assert_eq!(
        refinement.version_control_conflict_marker_ours,
        Some(theme::try_parse_color("#aa0000").unwrap())
    );
}

#[test]
fn syntax_overrides_empty_style_produces_no_overrides() {
    let style = ThemeStyleContent::default();
    assert!(syntax_overrides(&style).is_empty());
}

#[test]
fn syntax_overrides_parses_both_colors() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "function".into(),
        HighlightStyleContent {
            color: Some("#123456".into()),
            background_color: Some("#abcdef".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(
        overrides[0].1.color,
        Some(theme::try_parse_color("#123456").unwrap())
    );
    assert_eq!(
        overrides[0].1.background_color,
        Some(theme::try_parse_color("#abcdef").unwrap())
    );
}

#[test]
fn syntax_overrides_parses_font_style_italic() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            font_style: Some(settings::FontStyleContent::Italic),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_style, Some(FontStyle::Italic));
}

#[test]
fn syntax_overrides_parses_font_style_oblique() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            font_style: Some(settings::FontStyleContent::Oblique),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_style, Some(FontStyle::Oblique));
}

#[test]
fn syntax_overrides_parses_font_weight() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "heading".into(),
        HighlightStyleContent {
            font_weight: Some(FontWeightContent(700.0)),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.font_weight, Some(FontWeight::BOLD));
}

#[test]
fn syntax_overrides_keeps_valid_fields_when_color_is_invalid() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "invalid".into(),
        HighlightStyleContent {
            color: Some("not-a-color".into()),
            background_color: Some("#xyz".into()),
            font_weight: Some(FontWeightContent(800.0)),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides[0].1.color, None);
    assert_eq!(overrides[0].1.background_color, None);
    assert_eq!(overrides[0].1.font_weight, Some(FontWeight(800.0)));
}

#[test]
fn syntax_overrides_parses_short_hex_colors() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "short".into(),
        HighlightStyleContent {
            color: Some("#f0a".into()),
            background_color: Some("#0f08".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    assert_eq!(
        overrides[0].1.color,
        Some(theme::try_parse_color("#ff00aa").unwrap())
    );
    assert!(overrides[0].1.background_color.is_some());
}

#[test]
fn syntax_overrides_preserves_multiple_token_order_and_names() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "keyword".into(),
        HighlightStyleContent {
            color: Some("#ff0000".into()),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "string".into(),
        HighlightStyleContent {
            color: Some("#00ff00".into()),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "comment".into(),
        HighlightStyleContent {
            color: Some("#0000ff".into()),
            ..Default::default()
        },
    );
    let overrides = syntax_overrides(&style);
    let names: Vec<&str> = overrides.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["keyword", "string", "comment"]);
    assert_eq!(
        overrides[2].1.color,
        Some(theme::try_parse_color("#0000ff").unwrap())
    );
}

#[test]
fn syntax_overrides_empty_highlight_style_yields_default_style() {
    let mut style = ThemeStyleContent::default();
    style
        .syntax
        .insert("plain".into(), HighlightStyleContent::default());
    let overrides = syntax_overrides(&style);
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].0, "plain");
    assert_eq!(overrides[0].1.color, None);
    assert_eq!(overrides[0].1.background_color, None);
    assert_eq!(overrides[0].1.font_style, None);
    assert_eq!(overrides[0].1.font_weight, None);
}

#[test]
fn merge_player_colors_does_nothing_for_empty_overrides() {
    let mut players = PlayerColors::dark();
    let before = players.clone();
    merge_player_colors(&mut players, &[]);
    assert_eq!(players, before);
}

#[test]
fn merge_player_colors_updates_existing_player_fields() {
    let mut players = PlayerColors::dark();
    let cursor = theme::try_parse_color("#112233").unwrap();
    let background = theme::try_parse_color("#445566").unwrap();
    let selection = theme::try_parse_color("#778899").unwrap();
    let overrides = vec![PlayerColorContent {
        cursor: Some("#112233".into()),
        background: Some("#445566".into()),
        selection: Some("#778899".into()),
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, cursor);
    assert_eq!(players.0[0].background, background);
    assert_eq!(players.0[0].selection, selection);
    assert_eq!(players.0[1], PlayerColors::dark().0[1]);
}

#[test]
fn merge_player_colors_keeps_unspecified_fields() {
    let mut players = PlayerColors::dark();
    let original = players.0[0];
    let cursor = theme::try_parse_color("#102030").unwrap();
    let overrides = vec![PlayerColorContent {
        cursor: Some("#102030".into()),
        background: None,
        selection: None,
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, cursor);
    assert_eq!(players.0[0].background, original.background);
    assert_eq!(players.0[0].selection, original.selection);
}

#[test]
fn merge_player_colors_ignores_invalid_colors() {
    let mut players = PlayerColors::dark();
    let original = players.0[0];
    let overrides = vec![PlayerColorContent {
        cursor: Some("not-a-color".into()),
        background: Some("#ffffff".into()),
        selection: Some("bad".into()),
    }];
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0[0].cursor, original.cursor);
    assert_eq!(
        players.0[0].background,
        theme::try_parse_color("#ffffff").unwrap()
    );
    assert_eq!(players.0[0].selection, original.selection);
}

#[test]
fn merge_player_colors_appends_players_beyond_defaults() {
    let mut players = PlayerColors::dark();
    let default_len = players.0.len();
    let mut overrides: Vec<PlayerColorContent> = (0..default_len)
        .map(|_| PlayerColorContent {
            cursor: None,
            background: None,
            selection: None,
        })
        .collect();
    overrides.push(PlayerColorContent {
        cursor: Some("#abcdef".into()),
        background: Some("#123456".into()),
        selection: None,
    });
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0.len(), default_len + 1);
    let added = players.0[default_len];
    assert_eq!(added.cursor, theme::try_parse_color("#abcdef").unwrap());
    assert_eq!(added.background, theme::try_parse_color("#123456").unwrap());
    assert_eq!(added.selection, Hsla::default());
}

#[test]
fn merge_player_colors_appends_defaults_for_invalid_new_player() {
    let mut players = PlayerColors::dark();
    let default_len = players.0.len();
    let mut overrides: Vec<PlayerColorContent> = (0..default_len)
        .map(|_| PlayerColorContent {
            cursor: None,
            background: None,
            selection: None,
        })
        .collect();
    overrides.push(PlayerColorContent {
        cursor: Some("invalid".into()),
        background: Some("invalid".into()),
        selection: Some("invalid".into()),
    });
    merge_player_colors(&mut players, &overrides);
    assert_eq!(players.0.len(), default_len + 1);
    assert_eq!(players.0[default_len], theme::PlayerColor::default());
}

#[test]
fn merge_accent_colors_replaces_with_valid_colors() {
    let mut accents = theme::AccentColors::dark();
    let overrides = vec![
        AccentContent(Some("#ff0000".into())),
        AccentContent(Some("#00ff00".into())),
    ];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 2);
    assert_eq!(accents.0[0], theme::try_parse_color("#ff0000").unwrap());
    assert_eq!(accents.0[1], theme::try_parse_color("#00ff00").unwrap());
}

#[test]
fn merge_accent_colors_filters_invalid_and_missing_colors() {
    let mut accents = theme::AccentColors::dark();
    let overrides = vec![
        AccentContent(Some("#ff0000".into())),
        AccentContent(None),
        AccentContent(Some("bad".into())),
        AccentContent(Some("#0000ff".into())),
    ];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 2);
    assert_eq!(accents.0[0], theme::try_parse_color("#ff0000").unwrap());
    assert_eq!(accents.0[1], theme::try_parse_color("#0000ff").unwrap());
}

#[test]
fn merge_accent_colors_all_invalid_leaves_colors_unchanged() {
    let mut accents = theme::AccentColors::dark();
    let before = accents.clone();
    let overrides = vec![AccentContent(None), AccentContent(Some("invalid".into()))];
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents, before);
}

#[test]
fn merge_accent_colors_can_grow_past_default_count() {
    let mut accents = theme::AccentColors::dark();
    let overrides: Vec<AccentContent> = (0..20)
        .map(|index| {
            let color = format!("#{:02x}1122", index * 10);
            AccentContent(Some(color.into()))
        })
        .collect();
    merge_accent_colors(&mut accents, &overrides);
    assert_eq!(accents.0.len(), 20);
    assert_eq!(accents.0[19], theme::try_parse_color("#be1122").unwrap());
}

pub(crate) fn minimal_theme_content(
    name: &str,
    appearance: theme::AppearanceContent,
    style: ThemeStyleContent,
) -> ThemeContent {
    ThemeContent {
        name: name.to_string(),
        appearance,
        style,
    }
}

pub(crate) fn minimal_family_content(name: &str, themes: Vec<ThemeContent>) -> ThemeFamilyContent {
    ThemeFamilyContent {
        name: name.to_string(),
        author: "Author".to_string(),
        themes,
    }
}

#[test]
fn refine_theme_family_preserves_metadata_and_theme_order() {
    let family = refine_theme_family(minimal_family_content(
        "Family",
        vec![
            minimal_theme_content(
                "Light",
                theme::AppearanceContent::Light,
                ThemeStyleContent::default(),
            ),
            minimal_theme_content(
                "Dark",
                theme::AppearanceContent::Dark,
                ThemeStyleContent::default(),
            ),
        ],
    ));
    assert_eq!(family.name.as_ref(), "Family");
    assert_eq!(family.author.as_ref(), "Author");
    assert!(!family.id.is_empty());
    assert_eq!(family.themes.len(), 2);
    assert_eq!(family.themes[0].name.as_ref(), "Light");
    assert_eq!(family.themes[0].appearance, theme::Appearance::Light);
    assert_eq!(family.themes[1].name.as_ref(), "Dark");
    assert_eq!(family.themes[1].appearance, theme::Appearance::Dark);
}

#[test]
fn refine_theme_family_assigns_fresh_ids_and_default_scales() {
    let content = || {
        minimal_family_content(
            "Family",
            vec![minimal_theme_content(
                "T",
                theme::AppearanceContent::Dark,
                ThemeStyleContent::default(),
            )],
        )
    };
    let first = refine_theme_family(content());
    let second = refine_theme_family(content());
    assert_ne!(first.id, second.id);
    assert!(!first.themes[0].id.is_empty());
    assert_ne!(first.themes[0].id, second.themes[0].id);
    assert_eq!(first.scales.gray.name().as_ref(), "Gray");
    assert_eq!(first.scales.white.name().as_ref(), "White");
}

#[test]
fn refine_theme_light_uses_light_status_defaults_and_dark_uses_dark() {
    let light = refine_theme(&minimal_theme_content(
        "Light",
        theme::AppearanceContent::Light,
        ThemeStyleContent::default(),
    ));
    let dark = refine_theme(&minimal_theme_content(
        "Dark",
        theme::AppearanceContent::Dark,
        ThemeStyleContent::default(),
    ));
    assert_eq!(light.status().error, theme::StatusColors::light().error);
    assert_eq!(dark.status().error, theme::StatusColors::dark().error);
    assert_eq!(
        light.players().local(),
        theme::PlayerColors::light().local()
    );
    assert_eq!(dark.players().local(), theme::PlayerColors::dark().local());
}

#[test]
fn refine_theme_applies_style_window_background_from_content() {
    let mut style = ThemeStyleContent::default();
    style.window_background_appearance = Some(WindowBackgroundContent::Blurred);
    let theme = refine_theme(&minimal_theme_content(
        "Blurred",
        theme::AppearanceContent::Dark,
        style,
    ));
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Blurred
    );
}

#[test]
fn refine_theme_ignores_invalid_syntax_colors_and_keeps_valid_styles() {
    let mut style = ThemeStyleContent::default();
    style.syntax.insert(
        "valid".to_string(),
        HighlightStyleContent {
            color: Some("#112233".into()),
            font_style: Some(FontStyleContent::Italic),
            ..Default::default()
        },
    );
    style.syntax.insert(
        "invalid".to_string(),
        HighlightStyleContent {
            color: Some("not-a-color".into()),
            ..Default::default()
        },
    );
    let theme = refine_theme(&minimal_theme_content(
        "Syntax",
        theme::AppearanceContent::Dark,
        style,
    ));
    let valid = theme
        .syntax()
        .style_for_name("valid")
        .expect("valid syntax scope");
    assert_eq!(
        valid.color,
        Some(theme::try_parse_color("#112233").unwrap())
    );
    assert_eq!(valid.font_style, Some(gpui::FontStyle::Italic));
    let invalid = theme
        .syntax()
        .style_for_name("invalid")
        .expect("invalid syntax scope exists");
    assert_eq!(invalid.color, None);
}

#[test]
fn refine_theme_applies_explicit_status_color_with_default_background() {
    let mut style = ThemeStyleContent::default();
    style.status.created = Some("#123456".into());
    let theme = refine_theme(&minimal_theme_content(
        "Status",
        theme::AppearanceContent::Dark,
        style,
    ));
    let created = theme::try_parse_color("#123456").unwrap();
    assert_eq!(theme.status().created, created);
    assert_eq!(theme.status().created_background, created.opacity(0.25));
}

#[test]
fn refine_theme_applies_accent_and_player_overrides() {
    let mut style = ThemeStyleContent::default();
    style.accents = vec![::settings::AccentContent(Some("#112233".into()))];
    let mut player = ::settings::PlayerColorContent {
        cursor: Some("#445566".into()),
        background: None,
        selection: None,
    };
    player.cursor = Some("#445566".into());
    style.players = vec![player];
    let theme = refine_theme(&minimal_theme_content(
        "Colors",
        theme::AppearanceContent::Dark,
        style,
    ));
    let local = theme.players().local();
    assert_eq!(local.cursor, theme::try_parse_color("#445566").unwrap());
    assert_eq!(
        theme.accents().0[0],
        theme::try_parse_color("#112233").unwrap()
    );
}

#[test]
fn refine_theme_applies_explicit_colors_and_status_colors() {
    let mut style = ThemeStyleContent::default();
    style.colors.text = Some("#112233".into());
    style.colors.background = Some("#445566".into());
    style.status.error = Some("#aa0000".into());
    let theme = refine_theme(&ThemeContent {
        name: "Custom".into(),
        appearance: theme::AppearanceContent::Dark,
        style,
    });
    assert_eq!(
        theme.styles.colors.text,
        theme::try_parse_color("#112233").unwrap()
    );
    assert_eq!(
        theme.styles.colors.background,
        theme::try_parse_color("#445566").unwrap()
    );
    assert_eq!(
        theme.styles.status.error,
        theme::try_parse_color("#aa0000").unwrap()
    );
}

#[test]
fn refine_theme_defaults_window_background_to_opaque() {
    let theme = refine_theme(&ThemeContent {
        name: "Default".into(),
        appearance: theme::AppearanceContent::Dark,
        style: ThemeStyleContent::default(),
    });
    assert_eq!(
        theme.window_background_appearance(),
        gpui::WindowBackgroundAppearance::Opaque
    );
}
