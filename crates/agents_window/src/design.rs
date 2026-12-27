use gpui::{App, Hsla, Pixels, Window, px};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_XLARGE, prelude::*, utils::TRAFFIC_LIGHT_PADDING};

pub(crate) const COLUMN_WIDTH: Pixels = px(768.);
pub(crate) const COLUMN_INSET: Pixels = px(16.);
pub(crate) const COLUMN_MARGIN: Pixels = px(8.);
pub(crate) const FIRST_BLOCK_GAP: Pixels = px(28.);
pub(crate) const BLOCK_GAP: Pixels = px(16.);
pub(crate) const BUBBLE_RADIUS: Pixels = px(14.);
pub(crate) const BUBBLE_MAX_FRACTION: f32 = 0.8;
pub(crate) const CARD_RADIUS: Pixels = GLASS_RADIUS_XLARGE;
pub(crate) const THUMBNAIL_HEIGHT: Pixels = px(80.);
pub(crate) const THUMBNAIL_MAX_WIDTH: Pixels = px(144.);
pub(crate) const ROUND_BUTTON_SIDE: Pixels = px(28.);
/// How far the effort button moves over the empty end of the model button beside it.
pub(crate) const EFFORT_PULL: Pixels = px(-4.);
pub(crate) const HARNESS_ICON_GAP: Pixels = px(8.);
/// From the sides of the plan's card to its header and steps, and the room above and below them.
pub(crate) const PLAN_INSET: Pixels = px(16.);
pub(crate) const PLAN_PADDING_TOP: Pixels = px(9.);
pub(crate) const PLAN_PADDING_BOTTOM: Pixels = px(11.);
pub(crate) const PLAN_ROW_HEIGHT: Pixels = px(28.);
const QUESTION_PADDING: Pixels = px(16.);
const QUESTION_PADDING_BOTTOM: Pixels = px(14.);
const QUESTION_GAP: Pixels = px(12.);
/// Between the plus button and the choice beside it.
pub(crate) const PLUS_GAP: Pixels = px(6.);
/// Between the text of a choice and its chevron.
pub(crate) const CHEVRON_GAP: Pixels = px(6.);
/// Between the context ring and the round button.
pub(crate) const RING_GAP: Pixels = px(4.);
/// Between an icon and its name in the line under the message field.
pub(crate) const LOCATION_ICON_GAP: Pixels = px(5.);
/// The room the line under the message field of a conversation takes, less than the line is high,
/// and the room below it. Together they put the line as close to the card and as far from the
/// window's edge as the design has it.
pub(crate) const FOOTER_ROOM: Pixels = px(18.);
pub(crate) const FOOTER_BOTTOM: Pixels = px(15.);

const DARK_LINK_LIGHTENING: f32 = 0.25;
const DARK_COMPOSER_BORDER: f32 = 0.12;
const LIGHT_COMPOSER_BORDER: f32 = 0.12;

/// Links and "Review". On a dark theme lighter than its accent, which is too dim on these surfaces.
pub(crate) fn link_color(cx: &App) -> Hsla {
    let accent = cx.theme().colors().text_accent;
    if cx.theme().appearance().is_light() {
        accent
    } else {
        accent.blend(gpui::white().opacity(DARK_LINK_LIGHTENING))
    }
}

/// The outline of the message field, which the theme's border colors are too dark for.
pub(crate) fn composer_border(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::black().opacity(LIGHT_COMPOSER_BORDER)
    } else {
        gpui::white().opacity(DARK_COMPOSER_BORDER)
    }
}

/// A question that waits for an answer: warm, so that it stands out from what only reports.
pub(crate) fn question_card(cx: &App) -> Div {
    ui::raised_card(CARD_RADIUS, cx)
        .flex()
        .flex_col()
        .px(QUESTION_PADDING)
        .pt(QUESTION_PADDING)
        .pb(QUESTION_PADDING_BOTTOM)
        .gap(QUESTION_GAP)
        .border_color(question_border())
        .bg(amber().opacity(0.06))
}

/// The warning sign of a question. Light themes keep their own warning colour.
pub(crate) fn question_icon_color(cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        Color::Warning
    } else {
        Color::Custom(amber())
    }
}

/// "1 of 3 done" steps back further on a dark theme.
pub(crate) fn plan_count_color(cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        Color::Muted
    } else {
        Color::Placeholder
    }
}

/// The command or request a question is about: opaque, so that the warmth of the card stays out.
pub(crate) fn question_code_fill(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        return ui::flat_card_fill(cx);
    }
    cx.theme()
        .colors()
        .editor_background
        .blend(ui::flat_card_fill(cx))
}

pub(crate) fn question_border() -> Hsla {
    amber().opacity(0.4)
}

/// The same in every theme: themes paint warnings from yellow to nearly red.
fn amber() -> Hsla {
    gpui::rgb(0xd99a3d).into()
}

/// The text of the choices in the message field's controls, such as the mode: quiet in dark
/// themes, where the model alone stands out.
pub(crate) fn option_color(light: Color, cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        light
    } else {
        Color::Muted
    }
}

/// The line under what the turn does, which the theme's border colors are too dark for.
pub(crate) fn strip_border(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        cx.theme().colors().border_variant
    } else {
        composer_border(cx)
    }
}

/// What people read and write in a conversation, brighter than the text around it in dark themes.
pub(crate) fn message_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        cx.theme().colors().text
    } else {
        ui::strong_text(cx)
    }
}

/// Past the caret, which dark themes would otherwise draw over the first letter of the
/// placeholder.
pub(crate) fn placeholder_inset(cx: &App) -> Pixels {
    if cx.theme().appearance().is_light() {
        px(0.)
    } else {
        px(2.)
    }
}

pub(crate) fn column() -> Div {
    div().mx_auto().w_full().min_w_0().max_w(COLUMN_WIDTH)
}

/// Where the contents of the title row start, to keep clear of the window's buttons.
pub(crate) fn window_controls_inset(window: &Window) -> Pixels {
    let hides_controls = window.is_fullscreen() || window.is_simple_fullscreen();
    match PlatformStyle::platform() {
        PlatformStyle::Mac if !hides_controls => px(TRAFFIC_LIGHT_PADDING),
        PlatformStyle::Mac | PlatformStyle::Linux | PlatformStyle::Windows => {
            ui::TITLE_ROW_EDGE_PADDING
        }
    }
}
