use gpui::{App, Hsla, Pixels, px};
use theme::ActiveTheme as _;
use ui::{GLASS_RADIUS_XLARGE, prelude::*};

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

const DARK_RAISED_LIGHT: f32 = 0.06;
const LIGHT_RAISED_SHADE: f32 = 0.04;
const DARK_LINK_LIGHTENING: f32 = 0.25;
const DARK_COMPOSER_BORDER: f32 = 0.12;
const LIGHT_COMPOSER_BORDER: f32 = 0.12;

pub(crate) fn raised_fill(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::black().opacity(LIGHT_RAISED_SHADE)
    } else {
        gpui::white().opacity(DARK_RAISED_LIGHT)
    }
}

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

pub(crate) fn raised_card(corner_radius: Pixels, cx: &App) -> Div {
    div()
        .relative()
        .rounded(corner_radius)
        .border_1()
        .border_color(cx.theme().colors().border_variant)
        .bg(raised_fill(cx))
}

/// A question that waits for an answer: warm, so that it stands out from what only reports.
pub(crate) fn question_card(cx: &App) -> Div {
    raised_card(CARD_RADIUS, cx)
        .border_color(question_border())
        .bg(amber().opacity(0.06))
}

pub(crate) fn question_border() -> Hsla {
    amber().opacity(0.4)
}

/// The same in every theme: themes paint warnings from yellow to nearly red.
fn amber() -> Hsla {
    gpui::rgb(0xd99a3d).into()
}

/// The colour of "failed", softer than the theme's pure error red.
pub(crate) fn failure_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::rgb(0xc0453a).into()
    } else {
        gpui::rgb(0xe5756a).into()
    }
}

pub(crate) fn column() -> Div {
    div().mx_auto().w_full().min_w_0().max_w(COLUMN_WIDTH)
}
