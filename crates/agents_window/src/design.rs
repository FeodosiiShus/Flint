use gpui::{App, Hsla, Pixels, Window, px};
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
pub(crate) const EFFORT_PULL: Pixels = px(-6.);
pub(crate) const HARNESS_ICON_GAP: Pixels = px(8.);
/// The rail at the right of the conversation, one mark for each of your messages.
pub(crate) const MESSAGE_RAIL_WIDTH: Pixels = px(24.);
pub(crate) const MESSAGE_MARK_WIDTH: Pixels = px(10.);
pub(crate) const MESSAGE_MARK_ACTIVE_WIDTH: Pixels = px(16.);
pub(crate) const MESSAGE_MARK_HEIGHT: Pixels = px(2.);
pub(crate) const MESSAGE_MARK_ACTIVE_HEIGHT: Pixels = px(3.);
/// How much room one mark takes when there are more messages than the rail can space out.
pub(crate) const MESSAGE_MARK_MIN_SLOT: Pixels = px(4.);
/// How far apart the marks stand when the rail is not full.
pub(crate) const MESSAGE_MARK_STEP: Pixels = px(12.);
/// Between the rail and the conversation, and between the rail and the scrollbar.
pub(crate) const MESSAGE_RAIL_GAP: Pixels = px(8.);
/// The popover beside a mark of the rail, with the beginning of its message and its answer.
pub(crate) const MESSAGE_PREVIEW_WIDTH: Pixels = px(272.);
pub(crate) const MESSAGE_PREVIEW_GAP: Pixels = px(8.);
pub(crate) const MESSAGE_PREVIEW_PADDING: Pixels = px(12.);
pub(crate) const MESSAGE_PREVIEW_TEXT_GAP: Pixels = px(6.);
/// How many characters of a message or an answer the preview starts with.
pub(crate) const MESSAGE_PREVIEW_CHARS: usize = 180;
pub(crate) const PLAN_ROW_HEIGHT: Pixels = px(28.);
pub(crate) const SESSION_ROW_HEIGHT: Pixels = px(32.);
const QUESTION_PADDING: Pixels = px(15.);
const QUESTION_GAP: Pixels = px(12.);
const QUESTION_FILL_OPACITY: f32 = 0.06;
/// Between the text of a choice and its chevron.
pub(crate) const CHEVRON_GAP: Pixels = px(6.);
/// Between an icon and its name in the line under the message field.
pub(crate) const LOCATION_ICON_GAP: Pixels = px(6.);
/// The room the line under the message field of a conversation takes, less than the line is high,
/// and the room below it. Together they put the line as close to the card and as far from the
/// window's edge as the design has it.
pub(crate) const FOOTER_ROOM: Pixels = px(18.);
pub(crate) const FOOTER_BOTTOM: Pixels = px(15.);

const DARK_COMPOSER_BORDER: f32 = 0.12;
const LIGHT_COMPOSER_BORDER: f32 = 0.12;

/// The outline of the message field, which the theme's border colors are too dark for.
pub(crate) fn composer_border(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::black().opacity(LIGHT_COMPOSER_BORDER)
    } else {
        gpui::white().opacity(DARK_COMPOSER_BORDER)
    }
}

fn question_surface(cx: &App) -> Div {
    ui::raised_card(CARD_RADIUS, cx)
        .flex()
        .flex_col()
        .p(QUESTION_PADDING)
        .gap(QUESTION_GAP)
}

/// A question that waits for an answer.
pub(crate) fn question_card(cx: &App) -> Div {
    question_surface(cx).border_color(composer_border(cx))
}

pub(crate) fn approval_card(cx: &App) -> Div {
    question_surface(cx)
        .border_color(question_border())
        .bg(ui::amber().opacity(QUESTION_FILL_OPACITY))
}

/// The title of a question is as bright as the title of the conversation on a dark theme.
pub(crate) fn question_title_color(cx: &App) -> Color {
    if cx.theme().appearance().is_light() {
        Color::Default
    } else {
        Color::Custom(ui::strong_text(cx))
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
    ui::amber().opacity(0.4)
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
    platform_title_bar::title_bar_start_padding(window, false)
}
