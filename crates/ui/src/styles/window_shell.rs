//! What the editor window and the Agents window have in common, so that they look like one
//! application when `⌘I` swaps one for the other.

use gpui::{App, Hsla, Pixels, px};

use crate::prelude::*;
use crate::{GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, ToolbarWidgetColors};

/// The width of the sidebar until the user drags its edge.
pub const SIDEBAR_WIDTH: Pixels = px(260.);
/// How far the rows and controls of the sidebar end before its edges.
pub const SIDEBAR_INSET: Pixels = px(8.);
pub const SEARCH_FIELD_HEIGHT: Pixels = px(30.);
/// The button at the foot of the sidebar.
pub const SIDEBAR_BUTTON_HEIGHT: Pixels = px(32.);
pub const SIDEBAR_BUTTON_RADIUS: Pixels = GLASS_RADIUS_MEDIUM;
pub const SELECTED_ROW_RADIUS: Pixels = GLASS_RADIUS_SMALL;
/// The row of the file tabs and the row of the tabs of the bottom side.
pub const TAB_ROW_HEIGHT: Pixels = px(40.);
/// Between a pane's row of tabs and what its tab shows.
pub const TAB_ROW_GAP: Pixels = px(2.);
/// The tab of a project or of a file, drawn by [`crate::PillTab`].
pub const PILL_TAB_HEIGHT: Pixels = px(28.);
pub const PILL_TAB_RADIUS: Pixels = GLASS_RADIUS_MEDIUM;
pub const PILL_TAB_PADDING: Pixels = px(10.);
pub const PILL_TAB_GAP: Pixels = px(2.);
/// Between the text tabs of a side, drawn by [`crate::SideTab`].
pub const SIDE_TAB_GAP: Pixels = px(14.);

/// The light fill of what is open or selected, and of what is under the mouse.
pub const OPEN_FILL_OPACITY: f32 = 0.09;
pub const HOVER_FILL_OPACITY: f32 = 0.06;

const STRONG_TEXT_LIGHT: f32 = 0.6;
const DARK_RAISED_LIGHT: f32 = 0.06;
const LIGHT_RAISED_SHADE: f32 = 0.04;

/// White over a dark theme and black over a light one.
pub fn light_fill(opacity: f32, cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::black().opacity(opacity)
    } else {
        gpui::white().opacity(opacity)
    }
}

/// The text of what is open, where the design sets it apart from other text. Themes name no
/// colour above `text`, so it is that colour taken towards white, in light themes towards black.
pub fn strong_text(cx: &App) -> Hsla {
    cx.theme()
        .colors()
        .text
        .blend(light_fill(STRONG_TEXT_LIGHT, cx))
}

/// The colours of controls and rows on the frame or in an island, with light fills of these
/// strengths. Without glass they are the theme's opaque element colours.
pub fn light_fills(hover: f32, open: f32, cx: &App) -> ToolbarWidgetColors {
    if !crate::bar_is_glass(cx) {
        return ToolbarWidgetColors::current(cx);
    }
    ToolbarWidgetColors {
        hover: light_fill(hover, cx),
        open: light_fill(open, cx),
        ..ToolbarWidgetColors::on_frame(cx)
    }
}

pub fn window_fills(cx: &App) -> ToolbarWidgetColors {
    light_fills(HOVER_FILL_OPACITY, OPEN_FILL_OPACITY, cx)
}

/// The fill of a surface the user acts on, which is lighter than what is behind it.
pub fn raised_fill(cx: &App) -> Hsla {
    let opacity = if cx.theme().appearance().is_light() {
        LIGHT_RAISED_SHADE
    } else {
        DARK_RAISED_LIGHT
    };
    light_fill(opacity, cx)
}

pub fn raised_card(corner_radius: Pixels, cx: &App) -> Div {
    div()
        .relative()
        .rounded(corner_radius)
        .border_1()
        .border_color(cx.theme().colors().border_variant)
        .bg(raised_fill(cx))
}

/// A field that holds an icon and a line of text.
pub fn field(cx: &App) -> Div {
    raised_card(GLASS_RADIUS_MEDIUM, cx)
        .border_color(gpui::transparent_black())
        .h_flex()
        .flex_none()
        .h_7()
        .px_2()
        .gap_1p5()
}
