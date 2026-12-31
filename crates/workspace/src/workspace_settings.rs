use std::{num::NonZeroUsize, path::PathBuf, time::Duration};

use collections::HashMap;
use gpui::{App, Pixels, Subscription, px};
use serde::Deserialize;
pub use settings::{
    AutosaveSetting, BottomDockLayout, InactiveOpacity, PaneSplitDirectionHorizontal,
    PaneSplitDirectionVertical, RegisterSetting, RestoreOnStartupBehavior, Settings,
};
use settings::{CommandAliasTarget, SettingsStore};

#[derive(RegisterSetting)]
pub struct WorkspaceSettings {
    pub agents_window_notifications: bool,
    pub agents_window_predictive_typing: bool,
    pub agents_window_link_preview: bool,
    pub active_pane_modifiers: ActivePanelModifiers,
    pub bottom_dock_layout: settings::BottomDockLayout,
    pub pane_split_direction_horizontal: settings::PaneSplitDirectionHorizontal,
    pub pane_split_direction_vertical: settings::PaneSplitDirectionVertical,
    pub centered_layout: settings::CenteredLayoutSettings,
    pub confirm_quit: bool,
    pub autosave: AutosaveSetting,
    /// How long without input counts as idle for saving edited buffers, or `None` when idle
    /// saving is turned off.
    pub autosave_when_idle: Option<Duration>,
    pub restore_on_startup: settings::RestoreOnStartupBehavior,
    pub cli_default_open_behavior: settings::CliDefaultOpenBehavior,
    pub default_open_behavior: settings::DefaultOpenBehavior,
    pub restore_on_file_reopen: bool,
    pub reveal_if_open: bool,
    pub drop_target_size: f32,
    pub use_system_path_prompts: bool,
    pub use_system_prompts: bool,
    pub accessible_mode: bool,
    pub command_aliases: HashMap<String, CommandAliasTarget>,
    pub max_tabs: Option<NonZeroUsize>,
    pub when_closing_with_no_tabs: settings::CloseWindowWhenNoItems,
    pub on_new_window: settings::OnNewWindow,
    pub on_last_window_closed: settings::OnLastWindowClosed,
    pub text_rendering_mode: settings::TextRenderingMode,
    pub close_on_file_delete: bool,
    pub close_panel_on_toggle: bool,
    pub window_title_format: String,
    pub window_title_separator: String,
    pub use_system_window_tabs: bool,
    pub fullscreen_mode: settings::FullscreenMode,
    pub window_decorations: settings::WindowDecorations,
    pub focus_follows_mouse: FocusFollowsMouse,
    pub tool_window_bars: ToolWindowBarsSettings,
    pub tool_window_headers: ToolWindowHeadersSettings,
}

/// Below this icon size the bar uses IntelliJ's Compact Mode artwork and metrics.
pub(crate) const COMPACT_TOOL_WINDOW_ICON_SIZE_LIMIT: Pixels = px(18.);
const TOOL_WINDOW_BAR_ICON_SIZE: Pixels = px(20.);
const TOOL_WINDOW_BAR_ICON_SIZE_COMPACT: Pixels = px(16.);
const TOOL_WINDOW_BAR_BUTTON_PADDING: Pixels = px(18.);
const TOOL_WINDOW_BAR_BUTTON_PADDING_COMPACT: Pixels = px(16.);

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ToolWindowBarsSettings {
    pub icon_size: Pixels,
    pub show_names: bool,
}

impl ToolWindowBarsSettings {
    fn from_content(
        content: Option<&settings::ToolWindowBarsSettingsContent>,
        density: Option<settings::UiDensity>,
    ) -> Self {
        Self {
            icon_size: if density == Some(settings::UiDensity::Compact) {
                TOOL_WINDOW_BAR_ICON_SIZE_COMPACT
            } else {
                TOOL_WINDOW_BAR_ICON_SIZE
            },
            show_names: content.and_then(|bars| bars.show_names).unwrap_or(false),
        }
    }

    /// Whether the bar uses IntelliJ's Compact Mode: the 16x16 artwork and the compact metrics.
    pub(crate) fn uses_compact_icons(&self) -> bool {
        self.icon_size < COMPACT_TOOL_WINDOW_ICON_SIZE_LIMIT
    }

    pub fn bar_width(&self) -> Pixels {
        self.icon_size
            + if self.uses_compact_icons() {
                TOOL_WINDOW_BAR_BUTTON_PADDING_COMPACT
            } else {
                TOOL_WINDOW_BAR_BUTTON_PADDING
            }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ToolWindowHeadersSettings {
    pub always_show_actions: bool,
}

impl ToolWindowHeadersSettings {
    fn from_content(content: Option<&settings::ToolWindowHeadersSettingsContent>) -> Self {
        Self {
            always_show_actions: content
                .and_then(|headers| headers.always_show_actions)
                .unwrap_or(false),
        }
    }
}

/// IntelliJ's range and default for "Save files if the IDE is idle for N seconds".
const AUTOSAVE_WHEN_IDLE_SECONDS_RANGE: (u32, u32) = (1, 300);
const DEFAULT_AUTOSAVE_WHEN_IDLE_SECONDS: u32 = 15;

fn autosave_when_idle_delay(
    content: Option<&settings::AutosaveWhenIdleContent>,
) -> Option<Duration> {
    let content = content.copied().unwrap_or_default();
    if !content.enabled.unwrap_or(true) {
        return None;
    }
    let (min, max) = AUTOSAVE_WHEN_IDLE_SECONDS_RANGE;
    let seconds = content
        .seconds
        .unwrap_or(DEFAULT_AUTOSAVE_WHEN_IDLE_SECONDS)
        .clamp(min, max);
    Some(Duration::from_secs(u64::from(seconds)))
}

#[cfg(target_os = "macos")]
pub fn closing_last_window_quits_app(cx: &App) -> bool {
    WorkspaceSettings::get_global(cx)
        .on_last_window_closed
        .is_quit_app()
}

#[cfg(not(target_os = "macos"))]
pub fn closing_last_window_quits_app(_cx: &App) -> bool {
    true
}

#[derive(Copy, Clone, Deserialize)]
pub struct FocusFollowsMouse {
    pub enabled: bool,
    pub debounce: Duration,
}

#[derive(Copy, Clone, PartialEq, Debug, Default)]
pub struct ActivePanelModifiers {
    /// Opacity of inactive panels.
    /// When set to 1.0, the inactive panes have the same opacity as the active one.
    /// If set to 0, the inactive panes content will not be visible at all.
    /// Values are clamped to the [0.0, 1.0] range.
    ///
    /// Default: `1.0`
    // TODO: make this not an option, it is never None
    pub inactive_opacity: Option<InactiveOpacity>,
}

#[derive(Deserialize, RegisterSetting)]
pub struct TabBarSettings {
    pub show: bool,
    pub show_nav_history_buttons: bool,
    pub show_tab_bar_buttons: bool,
    pub show_pinned_tabs_in_separate_row: bool,
    pub show_hidden_tabs_button: bool,
}

impl Settings for WorkspaceSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let workspace = &content.workspace;
        Self {
            active_pane_modifiers: ActivePanelModifiers {
                inactive_opacity: Some(
                    workspace
                        .active_pane_modifiers
                        .expect("set in default.json")
                        .inactive_opacity
                        .expect("set in default.json"),
                ),
            },
            bottom_dock_layout: workspace.bottom_dock_layout.expect("set in default.json"),
            pane_split_direction_horizontal: workspace
                .pane_split_direction_horizontal
                .expect("set in default.json"),
            pane_split_direction_vertical: workspace
                .pane_split_direction_vertical
                .expect("set in default.json"),
            centered_layout: workspace.centered_layout.expect("set in default.json"),
            confirm_quit: workspace.confirm_quit.expect("set in default.json"),
            autosave: workspace.autosave.expect("set in default.json"),
            autosave_when_idle: autosave_when_idle_delay(workspace.autosave_when_idle.as_ref()),
            restore_on_startup: workspace.restore_on_startup.expect("set in default.json"),
            cli_default_open_behavior: workspace
                .cli_default_open_behavior
                .expect("set in default.json"),
            default_open_behavior: workspace
                .default_open_behavior
                .expect("set in default.json"),
            restore_on_file_reopen: workspace
                .restore_on_file_reopen
                .expect("set in default.json"),
            reveal_if_open: workspace.reveal_if_open.expect("set in default.json"),
            drop_target_size: workspace.drop_target_size.expect("set in default.json"),
            use_system_path_prompts: workspace
                .use_system_path_prompts
                .expect("set in default.json"),
            use_system_prompts: workspace.use_system_prompts.expect("set in default.json"),
            agents_window_notifications: workspace
                .agents_window_notifications
                .expect("set in default.json"),
            agents_window_predictive_typing: workspace
                .agents_window_predictive_typing
                .expect("set in default.json"),
            agents_window_link_preview: workspace
                .agents_window_link_preview
                .expect("set in default.json"),
            accessible_mode: workspace.accessible_mode.expect("set in default.json"),
            command_aliases: workspace.command_aliases.clone(),
            max_tabs: workspace.max_tabs,
            when_closing_with_no_tabs: workspace
                .when_closing_with_no_tabs
                .expect("set in default.json"),
            on_new_window: workspace.on_new_window.expect("set in default.json"),
            on_last_window_closed: workspace
                .on_last_window_closed
                .expect("set in default.json"),
            text_rendering_mode: workspace.text_rendering_mode.expect("set in default.json"),
            close_on_file_delete: workspace.close_on_file_delete.expect("set in default.json"),
            close_panel_on_toggle: workspace
                .close_panel_on_toggle
                .expect("set in default.json"),
            window_title_format: workspace
                .window_title_format
                .clone()
                .expect("set in default.json"),
            window_title_separator: workspace
                .window_title_separator
                .clone()
                .expect("set in default.json"),
            use_system_window_tabs: workspace
                .use_system_window_tabs
                .expect("set in default.json"),
            fullscreen_mode: workspace.fullscreen_mode.expect("set in default.json"),
            window_decorations: workspace.window_decorations.expect("set in default.json"),
            focus_follows_mouse: FocusFollowsMouse {
                enabled: workspace
                    .focus_follows_mouse
                    .expect("set in default.json")
                    .enabled
                    .unwrap_or(false),
                debounce: Duration::from_millis(
                    workspace
                        .focus_follows_mouse
                        .expect("set in default.json")
                        .debounce_ms
                        .unwrap_or(250),
                ),
            },
            tool_window_bars: ToolWindowBarsSettings::from_content(
                workspace.tool_window_bars.as_ref(),
                content.theme.ui_density,
            ),
            tool_window_headers: ToolWindowHeadersSettings::from_content(
                workspace.tool_window_headers.as_ref(),
            ),
        }
    }
}

/// Provides convenient access to whether "accessible mode" is enabled, mirroring
/// [`theme::ActiveTheme`] for the active theme. Import this trait to call
/// `cx.accessible_mode()`.
pub trait AccessibleMode {
    /// Returns whether accessible mode is enabled.
    fn accessible_mode(&self) -> bool;
}

impl AccessibleMode for App {
    fn accessible_mode(&self) -> bool {
        WorkspaceSettings::get_global(self).accessible_mode
    }
}

/// Observes changes to the accessible-mode setting, invoking `callback` with the
/// new value whenever it changes. Mirrors the common
/// `cx.observe_global::<SettingsStore>` pattern, but only fires when the value
/// actually changes. The returned [`Subscription`] must be retained for the
/// callback to keep firing.
pub fn observe_accessible_mode(
    cx: &mut App,
    mut callback: impl FnMut(bool, &mut App) + 'static,
) -> Subscription {
    let mut last = cx.accessible_mode();
    cx.observe_global::<SettingsStore>(move |cx| {
        let current = cx.accessible_mode();
        if current != last {
            last = current;
            callback(current, cx);
        }
    })
}

impl Settings for TabBarSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let tab_bar = content.tab_bar.clone().expect("set in default.json");
        TabBarSettings {
            show: tab_bar.show.expect("set in default.json"),
            show_nav_history_buttons: tab_bar
                .show_nav_history_buttons
                .expect("set in default.json"),
            show_tab_bar_buttons: tab_bar.show_tab_bar_buttons.expect("set in default.json"),
            show_pinned_tabs_in_separate_row: tab_bar
                .show_pinned_tabs_in_separate_row
                .expect("set in default.json"),
            show_hidden_tabs_button: tab_bar.show_hidden_tabs_button.unwrap_or(true),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BackgroundImageLayerSettings {
    pub path: PathBuf,
    pub opacity: u32,
    pub fill: settings::BackgroundImageFill,
    pub anchor: settings::BackgroundImageAnchor,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
}

impl BackgroundImageLayerSettings {
    fn from_content(content: Option<&settings::BackgroundImageLayerContent>) -> Option<Self> {
        let content = content?;
        let trimmed_path = content.path.as_deref()?.trim();
        if trimmed_path.is_empty() {
            return None;
        }
        let opacity = content.opacity.unwrap_or_default();
        Some(Self {
            path: PathBuf::from(shellexpand::tilde(trimmed_path).into_owned()),
            opacity: opacity.0.min(settings::BackgroundImageOpacity::MAX),
            fill: content.fill.unwrap_or_default(),
            anchor: content.anchor.unwrap_or_default(),
            flip_horizontal: content.flip_horizontal.unwrap_or_default(),
            flip_vertical: content.flip_vertical.unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, RegisterSetting)]
pub struct BackgroundImageSettings {
    pub editor_and_tools: Option<BackgroundImageLayerSettings>,
    pub empty_frame: Option<BackgroundImageLayerSettings>,
}

impl Settings for BackgroundImageSettings {
    fn from_settings(content: &settings::SettingsContent) -> Self {
        let Some(background_image) = content.project.background_image.as_ref() else {
            return Self::default();
        };
        let editor_and_tools = background_image.editor_and_tools.as_ref();
        let empty_frame = background_image.empty_frame.as_ref();
        Self {
            editor_and_tools: BackgroundImageLayerSettings::from_content(editor_and_tools),
            empty_frame: BackgroundImageLayerSettings::from_content(empty_frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::{ToolWindowBarsSettingsContent, ToolWindowHeadersSettingsContent, UiDensity};

    #[test]
    fn tool_window_bar_icon_and_width_follow_the_density() {
        for density in [None, Some(UiDensity::Default), Some(UiDensity::Comfortable)] {
            let bars = ToolWindowBarsSettings::from_content(None, density);
            assert_eq!(bars.icon_size, px(20.), "{density:?}");
            assert_eq!(bars.bar_width(), px(38.), "{density:?}");
            assert!(!bars.show_names, "{density:?}");
        }

        let compact = ToolWindowBarsSettings::from_content(None, Some(UiDensity::Compact));
        assert_eq!(compact.icon_size, px(16.));
        assert_eq!(compact.bar_width(), px(32.));
    }

    #[test]
    fn tool_window_bar_names_follow_the_setting() {
        let content = ToolWindowBarsSettingsContent {
            show_names: Some(true),
        };
        assert!(ToolWindowBarsSettings::from_content(Some(&content), None).show_names);
    }

    #[gpui::test]
    fn autosave_defaults_save_shortly_after_the_last_edit(cx: &mut App) {
        let store = SettingsStore::test(cx);
        let settings = store.get::<WorkspaceSettings>(None);
        assert_eq!(
            settings.autosave,
            AutosaveSetting::AfterDelay {
                milliseconds: settings::DelayMs(500)
            },
            "files are saved half a second after the last edit"
        );
        assert_eq!(
            settings.autosave_when_idle,
            Some(Duration::from_secs(15)),
            "files are saved after 15 seconds without input"
        );
    }

    #[gpui::test]
    fn after_delay_autosave_configs_keep_working(cx: &mut App) {
        let mut store = SettingsStore::test(cx);
        let result = store.set_user_settings(
            r#"{ "autosave": { "after_delay": { "milliseconds": 1000 } } }"#,
            cx,
        );
        assert!(result.result().is_ok());
        let settings = store.get::<WorkspaceSettings>(None);
        assert_eq!(
            settings.autosave,
            AutosaveSetting::AfterDelay {
                milliseconds: settings::DelayMs(1000)
            }
        );
        assert_eq!(settings.autosave_when_idle, Some(Duration::from_secs(15)));

        let result = store.set_user_settings(
            r#"{ "autosave": "off", "autosave_when_idle": { "enabled": false } }"#,
            cx,
        );
        assert!(result.result().is_ok());
        let settings = store.get::<WorkspaceSettings>(None);
        assert_eq!(settings.autosave, AutosaveSetting::Off);
        assert_eq!(settings.autosave_when_idle, None);
    }

    #[test]
    fn autosave_when_idle_seconds_are_clamped_like_intellij() {
        let idle_for = |seconds| {
            autosave_when_idle_delay(Some(&settings::AutosaveWhenIdleContent {
                enabled: Some(true),
                seconds: Some(seconds),
            }))
        };
        assert_eq!(idle_for(0), Some(Duration::from_secs(1)));
        assert_eq!(idle_for(42), Some(Duration::from_secs(42)));
        assert_eq!(idle_for(301), Some(Duration::from_secs(300)));
        assert_eq!(
            autosave_when_idle_delay(None),
            Some(Duration::from_secs(15))
        );
    }

    #[test]
    fn tool_window_headers_have_hover_only_actions_when_unset() {
        let expected = ToolWindowHeadersSettings {
            always_show_actions: false,
        };
        assert_eq!(ToolWindowHeadersSettings::from_content(None), expected);

        let unset = ToolWindowHeadersSettingsContent::default();
        assert_eq!(
            ToolWindowHeadersSettings::from_content(Some(&unset)),
            expected
        );
    }

    #[test]
    fn explicit_tool_window_header_values_override_defaults() {
        let content = ToolWindowHeadersSettingsContent {
            always_show_actions: Some(true),
        };
        assert_eq!(
            ToolWindowHeadersSettings::from_content(Some(&content)),
            ToolWindowHeadersSettings {
                always_show_actions: true,
            }
        );
    }
}
