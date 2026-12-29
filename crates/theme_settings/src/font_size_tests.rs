use ::settings::{SettingsContent, SettingsStore};
use gpui::{App, BorrowAppContext as _, TestAppContext, px};

use crate::*;

fn settings_with(update: impl FnOnce(&mut SettingsContent)) -> SettingsContent {
    let mut content: SettingsContent =
        ::settings::parse_json_with_comments(&::settings::default_settings())
            .expect("default settings");
    update(&mut content);
    content
}

fn theme_settings_with(update: impl FnOnce(&mut SettingsContent)) -> ThemeSettings {
    ThemeSettings::from_settings(&settings_with(update))
}

fn setup_app(cx: &mut App) {
    ::settings::init(cx);
    crate::init(theme::LoadThemes::JustBase, cx);
}

fn update_settings(cx: &mut App, update: impl FnOnce(&mut SettingsContent)) {
    cx.update_global::<SettingsStore, _>(|store, cx| {
        store.update_user_settings(cx, update);
    });
}

#[gpui::test]
fn settings_observer_resets_buffer_font_size_override_on_setting_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            ThemeSettings::get_global(cx).buffer_font_size_settings() + px(1.0)
        );
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.buffer_font_size = Some(::settings::FontSize(20.0));
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), px(20.0));
    });
}

#[gpui::test]
fn settings_observer_resets_ui_font_size_override_on_setting_change(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(2.0));
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size(cx),
            ThemeSettings::get_global(cx).ui_font_size_settings() + px(2.0)
        );
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.theme.ui_font_size = Some(::settings::FontSize(19.0));
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(19.0));
    });
}

#[gpui::test]
fn settings_observer_resets_markdown_preview_font_size_override_on_setting_change(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_markdown_preview_font_size(cx, |size| size + px(3.0));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        update_settings(cx, |content| {
            content.markdown_preview = Some(::settings::MarkdownPreviewSettingsContent {
                font_size: Some(::settings::FontSize(21.0)),
                ..Default::default()
            });
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(21.0)
        );
    });
}

#[gpui::test]
fn settings_observer_keeps_font_size_override_when_setting_is_unchanged(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        let adjusted = ThemeSettings::get_global(cx).buffer_font_size(cx);
        update_settings(cx, |content| {
            content.terminal.get_or_insert_default().copy_on_select = Some(true);
        });
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), adjusted);
    });
}

#[gpui::test]
fn increase_and_decrease_buffer_font_size_step_by_one_pixel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(1.0)
        );
        crate::increase_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(2.0)
        );
        crate::decrease_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size + px(1.0)
        );
        crate::decrease_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn buffer_font_size_adjustment_clamps_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::settings::adjust_buffer_font_size(cx, |size| size + px(500.0));
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            px(100.0)
        );
        crate::settings::adjust_buffer_font_size(cx, |_| px(-500.0));
        assert_eq!(ThemeSettings::get_global(cx).buffer_font_size(cx), px(6.0));
        crate::reset_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn adjusted_font_size_tracks_buffer_font_adjustment_and_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let base_size = ThemeSettings::get_global(cx).buffer_font_size_settings();
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(12.0));
        crate::settings::adjust_buffer_font_size(cx, |size| size + px(4.0));
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(16.0));
        crate::settings::adjust_buffer_font_size(cx, |_| px(100.0));
        assert_eq!(crate::adjusted_font_size(base_size, cx), px(100.0));
        crate::settings::adjust_buffer_font_size(cx, |_| px(6.0));
        assert_eq!(crate::adjusted_font_size(px(0.0), cx), px(6.0));
        crate::reset_buffer_font_size(cx);
        assert_eq!(crate::adjusted_font_size(px(12.0), cx), px(12.0));
    });
}

#[gpui::test]
fn ui_font_size_adjustment_updates_ui_font_size_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(3.0));
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size(cx),
            default_size + px(3.0)
        );
        assert_eq!(
            ThemeSettings::get_global(cx).ui_font_size_settings(),
            default_size
        );
        crate::reset_ui_font_size(cx);
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), default_size);
    });
}

#[gpui::test]
fn ui_font_size_adjustment_clamps_at_bounds(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |_| px(1000.0));
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(100.0));
        crate::adjust_ui_font_size(cx, |_| px(0.0));
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), px(6.0));
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn ui_font_size_adjustment_does_not_affect_adjusted_font_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(5.0));
        assert_eq!(crate::adjusted_font_size(px(10.0), cx), px(10.0));
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn reset_buffer_font_size_without_override_is_noop(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).buffer_font_size(cx);
        crate::reset_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).buffer_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn reset_ui_font_size_without_override_is_noop(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).ui_font_size(cx);
        crate::reset_ui_font_size(cx);
        assert_eq!(ThemeSettings::get_global(cx).ui_font_size(cx), default_size);
    });
}

#[gpui::test]
fn markdown_preview_font_size_overrides_and_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_size = ThemeSettings::get_global(cx).markdown_preview_font_size(cx);
        assert_eq!(
            default_size,
            ThemeSettings::get_global(cx).ui_font_size_settings()
        );
        crate::adjust_markdown_preview_font_size(cx, |size| size + px(4.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_size + px(4.0)
        );
        crate::reset_markdown_preview_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_size
        );
    });
}

#[gpui::test]
fn markdown_preview_font_size_ignores_temporary_ui_zoom(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        let default_preview = ThemeSettings::get_global(cx).markdown_preview_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(5.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            default_preview
        );
        crate::reset_ui_font_size(cx);
    });
}

#[gpui::test]
fn markdown_preview_font_size_uses_explicit_setting_and_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.markdown_preview = Some(::settings::MarkdownPreviewSettingsContent {
                font_size: Some(::settings::FontSize(24.0)),
                ..Default::default()
            });
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(24.0)
        );
        crate::adjust_markdown_preview_font_size(cx, |_| px(1000.0));
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(100.0)
        );
        crate::reset_markdown_preview_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).markdown_preview_font_size(cx),
            px(24.0)
        );
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_falls_back_to_buffer_size(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings = theme_settings_with(|content| {
            content.theme.git_commit_buffer_font_size = None;
            content.theme.buffer_font_size = Some(::settings::FontSize(17.0));
        });
        assert_eq!(settings.git_commit_buffer_font_size_settings(), None);
        assert_eq!(settings.git_commit_buffer_font_size(cx), px(17.0));
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_uses_explicit_setting_and_adjusts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        ::settings::init(cx);
        update_settings(cx, |content| {
            content.theme.git_commit_buffer_font_size = Some(::settings::FontSize(18.0));
        });
        crate::init(theme::LoadThemes::JustBase, cx);
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size_settings(),
            Some(px(18.0))
        );
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(18.0)
        );
        crate::adjust_git_commit_buffer_font_size(cx, |size| size + px(2.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(20.0)
        );
        crate::reset_git_commit_buffer_font_size(cx);
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(18.0)
        );
    });
}

#[gpui::test]
fn git_commit_buffer_font_size_adjustment_clamps(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::adjust_git_commit_buffer_font_size(cx, |_| px(500.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(100.0)
        );
        crate::adjust_git_commit_buffer_font_size(cx, |_| px(0.0));
        assert_eq!(
            ThemeSettings::get_global(cx).git_commit_buffer_font_size(cx),
            px(6.0)
        );
        crate::reset_git_commit_buffer_font_size(cx);
    });
}

#[gpui::test]
fn setup_ui_font_returns_configured_font_and_sets_rem_size(cx: &mut TestAppContext) {
    cx.update(|cx| setup_app(cx));
    let window = cx.add_empty_window();
    window.update(|window, cx| {
        let font = crate::setup_ui_font(window, cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(font, settings.ui_font);
        assert_eq!(window.rem_size(), settings.ui_font_size(cx));
    });
}

#[gpui::test]
fn provider_reflects_adjusted_font_sizes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        setup_app(cx);
        crate::increase_buffer_font_size(cx);
        crate::adjust_ui_font_size(cx, |size| size + px(2.0));
        let provider = theme::theme_settings(cx);
        let settings = ThemeSettings::get_global(cx);
        assert_eq!(provider.buffer_font_size(cx), settings.buffer_font_size(cx));
        assert_eq!(provider.ui_font_size(cx), settings.ui_font_size(cx));
    });
}
