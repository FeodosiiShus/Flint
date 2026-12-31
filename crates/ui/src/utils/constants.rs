use gpui::{App, Pixels, Window, px};
use theme::UiDensity;

pub const MACOS_SDK_26_OR_LATER: bool = cfg!(macos_sdk_26_or_later);

// Use pixels here instead of a rem-based size because the macOS traffic
// lights are a static size, and don't scale with the rest of the UI.
//
// Magic number: There is one extra pixel of padding on the left side due to
// the 1px border around the window on macOS apps.
pub const TRAFFIC_LIGHT_PADDING: f32 = if MACOS_SDK_26_OR_LATER { 78. } else { 71. };

const TITLE_BAR_BUTTON_MARGIN: Pixels = px(8.);
#[cfg(not(target_os = "windows"))]
const MAIN_TOOLBAR_HEIGHT: Pixels = px(40.);
#[cfg(not(target_os = "windows"))]
const MAIN_TOOLBAR_COMPACT_HEIGHT: Pixels = px(34.);
// IntelliJ's main toolbar combo widgets (project, VCS) take the 30 px main toolbar button
// height (`MainToolbar.Button.size`, 26 px compact) as their minimum height.
const TITLE_BAR_WIDGET_HEIGHT: Pixels = px(30.);
const TITLE_BAR_WIDGET_COMPACT_HEIGHT: Pixels = px(26.);
const TITLE_BAR_WIDGET_ICON_PADDING: Pixels = px(8.);

/// The height of the 1 px line a horizontal divider draws.
pub const DIVIDER_HEIGHT: Pixels = px(1.);

/// How far a window's title bar reaches from its top edge, down to where its
/// islands begin. Without a registered theme-settings provider the default
/// toolbar height stands in, so layout never panics for want of settings.
pub fn title_bar_extent(window: &Window, cx: &App) -> Pixels {
    platform_title_bar_height(window, cx).max(crate::TITLE_ROW_BUTTON_SIDE)
}

/// Returns the platform-appropriate title bar height.
///
/// On Windows, this returns a fixed height of 32px.
/// On other platforms, it scales with the window's rem size (1.75x) with a minimum of 34px.
/// Without a registered theme-settings provider the default height stands in.
#[cfg(not(target_os = "windows"))]
pub fn platform_title_bar_height(_window: &Window, cx: &App) -> Pixels {
    let Some(settings) = theme::try_theme_settings(cx) else {
        return MAIN_TOOLBAR_HEIGHT;
    };
    let default = match settings.ui_density(cx) {
        UiDensity::Compact => MAIN_TOOLBAR_COMPACT_HEIGHT,
        UiDensity::Default | UiDensity::Comfortable => MAIN_TOOLBAR_HEIGHT,
    };
    configured_title_bar_height(default, cx)
}

#[cfg(target_os = "windows")]
pub fn platform_title_bar_height(_window: &Window, cx: &App) -> Pixels {
    if theme::try_theme_settings(cx).is_none() {
        return px(32.);
    }
    // todo(windows) instead of hard coded size report the actual size to the Windows platform API
    configured_title_bar_height(px(32.), cx)
}

/// Returns the height of the title bar's project, VCS and worktree widgets.
///
/// With `title_bar.icon_size` set, the widgets grow to keep 4 px above and below their
/// scaled 16 px icons.
pub fn title_bar_widget_height(cx: &App) -> Pixels {
    let height = match theme::theme_settings(cx).ui_density(cx) {
        UiDensity::Compact => TITLE_BAR_WIDGET_COMPACT_HEIGHT,
        UiDensity::Default | UiDensity::Comfortable => TITLE_BAR_WIDGET_HEIGHT,
    };
    match crate::chrome_icon_scale(crate::ChromeRegion::TitleBar, cx) {
        Some(scale) => height.max(crate::TOOLBAR_ICON_SIDE * scale + TITLE_BAR_WIDGET_ICON_PADDING),
        None => height,
    }
}

fn configured_title_bar_height(default: Pixels, cx: &App) -> Pixels {
    let region = crate::ChromeRegion::TitleBar;
    let size = crate::ButtonSize::Default;
    match crate::chrome_height(region, cx) {
        Some(height) => height
            .max(crate::chrome_fit_height(region, size, cx))
            .max(title_bar_widget_height(cx)),
        None => match crate::chrome_button_height(region, size, cx) {
            Some(button_height) => default.max(button_height + TITLE_BAR_BUTTON_MARGIN),
            None => default,
        },
    }
}
