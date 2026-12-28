//! What the editor window and the Agents window have in common, so that they look like one
//! application when `⌘I` swaps one for the other.

use gpui::{App, BoxShadow, Hsla, Pixels, px};

use crate::prelude::*;
use crate::{GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, ToolbarWidgetColors};

/// The width of the sidebar until the user drags its edge.
pub const SIDEBAR_WIDTH: Pixels = px(260.);
/// How far the rows and controls of the sidebar end before its edges.
pub const SIDEBAR_INSET: Pixels = px(8.);
pub const SEARCH_FIELD_HEIGHT: Pixels = px(30.);
pub const FIELD_HEIGHT: Pixels = px(28.);
pub const FIELD_PADDING_X: Pixels = px(7.);
pub const FIELD_PADDING_Y: Pixels = px(3.);
pub const FIELD_GAP: Pixels = px(8.);
pub const FIELD_LINE_HEIGHT: Pixels = px(20.);
pub const FIELD_LABEL_GAP: Pixels = px(4.);
/// The button at the foot of the sidebar.
pub const SIDEBAR_BUTTON_HEIGHT: Pixels = px(32.);
pub const SIDEBAR_BUTTON_RADIUS: Pixels = GLASS_RADIUS_MEDIUM;
pub const SELECTED_ROW_RADIUS: Pixels = GLASS_RADIUS_SMALL;
/// The rows of lists and trees, drawn by [`crate::ListItem`].
pub const LIST_ROW_HEIGHT: Pixels = px(28.);
/// The rows of a sidebar and of lists beside the text being written.
pub const DENSE_ROW_HEIGHT: Pixels = px(24.);
pub const TREE_INDENT: Pixels = px(16.);
/// The round button that sends a message or stops the answer.
pub const ROUND_BUTTON_SIDE: Pixels = px(28.);
/// The row of the file tabs and the row of the tabs of the bottom side.
pub const TAB_ROW_HEIGHT: Pixels = px(40.);
/// Between a pane's row of tabs and what its tab shows.
pub const TAB_ROW_GAP: Pixels = px(2.);
/// The tab of a project or of a file, drawn by [`crate::PillTab`].
pub const PILL_TAB_HEIGHT: Pixels = px(28.);
pub const PILL_TAB_RADIUS: Pixels = GLASS_RADIUS_MEDIUM;
pub const PILL_TAB_PADDING: Pixels = px(10.);
pub const PILL_TAB_GAP: Pixels = px(2.);
/// The title and the group of actions in the title row, 4 px from its edges.
pub const TITLE_ROW_ITEM_HEIGHT: Pixels = px(32.);
pub const TITLE_ROW_ITEM_RADIUS: Pixels = GLASS_RADIUS_MEDIUM;
/// The icons of the title and of its actions, 16 px.
pub const TITLE_ROW_PLAIN_ICON_SIDE: Pixels = px(16.);
/// The icon buttons at both ends of the title row, of both windows.
pub const TITLE_ROW_BUTTON_SIDE: Pixels = px(28.);
pub const TITLE_ROW_BUTTON_GAP: Pixels = px(4.);
/// From the edge of the window to the first and the last of these buttons.
pub const TITLE_ROW_EDGE_PADDING: Pixels = px(12.);
/// The least room between the title and the actions, which also moves the window.
pub const TITLE_ROW_MIN_GAP: Pixels = px(24.);
/// Between the text tabs of a side, drawn by [`crate::SideTab`].
pub const SIDE_TAB_GAP: Pixels = px(14.);

/// The light fill of what is open or selected, and of what is under the mouse.
pub const OPEN_FILL_OPACITY: f32 = 0.09;
pub const HOVER_FILL_OPACITY: f32 = 0.06;
pub const PRESSED_FILL_OPACITY: f32 = 0.14;

const FOCUS_RING_WIDTH: Pixels = px(2.);

const STRONG_TEXT_LIGHT: f32 = 0.6;
const SEPARATOR_OPACITY: f32 = 0.12;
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

/// A thin line that shows on every surface. The theme's `border_variant` is a colour for the
/// editor: on the frame of a light theme it can't be seen.
pub fn separator_color(cx: &App) -> Hsla {
    light_fill(SEPARATOR_OPACITY, cx)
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
        .h(FIELD_HEIGHT)
        .px(FIELD_PADDING_X)
        .gap(FIELD_GAP)
}

/// The same in every theme: themes paint warnings from yellow to nearly red.
pub fn amber() -> Hsla {
    gpui::rgb(0xd99a3d).into()
}

/// The sign and words of what waits for the user.
pub fn waiting_color(cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        Color::Custom(gpui::rgb(0x735c00).into())
    } else {
        Color::Custom(amber())
    }
}

/// The colour of "failed" and of what deletes something, softer than the theme's error red.
pub fn danger_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::rgb(0xa8352a).into()
    } else {
        gpui::rgb(0xf1655c).into()
    }
}

pub fn link_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::rgb(0x3550bd).into()
    } else {
        gpui::rgb(0x749cea).into()
    }
}

pub fn scrim_color(cx: &App) -> Hsla {
    let opacity = if cx.theme().appearance().is_light() {
        0.16
    } else {
        0.28
    };
    gpui::black().opacity(opacity)
}

/// The ring of a control that the keyboard is on. It lies inside the edge of the control, so it
/// takes no room, and no container cuts it off.
pub fn keyboard_focus_ring(color: Hsla) -> BoxShadow {
    BoxShadow::new(px(0.), px(0.), color)
        .spread_radius(FOCUS_RING_WIDTH)
        .inset()
}
