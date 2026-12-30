//! The text styles of the agents window. Everything drawn in it takes its size, line height and
//! font from here, so the interface and buffer font settings reach all of it.

mod field_code;

use editor::{Editor, EditorElement, EditorStyle};
use gpui::{
    AbsoluteLength, App, CornersRefinement, DefiniteLength, Entity, Font, FontWeight, Hsla, Length,
    Pixels, Styled, TextStyle, TextStyleRefinement, UnderlineStyle, WhiteSpace, Window, point, px,
    relative,
};
use markdown::{
    BlockQuoteKindColors, CodeBlockFold, CodeBlockPadding, CodeBlockRenderer, CopyButtonVisibility,
    HeadingLevelMetrics, LinkUnderline, Markdown, MarkdownElement, MarkdownFont, MarkdownStyle,
    WrapButtonVisibility,
};
use settings::Settings as _;
use theme::ActiveTheme as _;
use theme_settings::ThemeSettings;
use ui::{GLASS_RADIUS_MEDIUM, TextSize};

const MESSAGE_LINE_HEIGHT: f32 = 1.53;
const BODY_LINE_HEIGHT: f32 = 1.5;
/// The line height of short notes and single-line fields.
const NOTE_LINE_HEIGHT: f32 = 1.4;
const OUTPUT_LINE_HEIGHT: f32 = 1.55;
const PARAGRAPH_SPACING: Pixels = px(12.);
const HEADING_GAP_BEFORE: Pixels = px(20.);
const HEADING_GAP_AFTER: Pixels = px(8.);
const HEADING_REFERENCE_FONT_SIZE: Pixels = px(15.);
const INLINE_CODE_REFERENCE_FONT_SIZE: Pixels = px(13.);
const HEADING_LEVEL_METRICS: [HeadingLevelMetrics; 6] = [
    HeadingLevelMetrics {
        font_size: px(22.),
        line_height: px(30.),
    },
    HeadingLevelMetrics {
        font_size: px(18.),
        line_height: px(26.),
    },
    HeadingLevelMetrics {
        font_size: px(16.),
        line_height: px(24.),
    },
    HeadingLevelMetrics {
        font_size: px(15.),
        line_height: px(23.),
    },
    HeadingLevelMetrics {
        font_size: px(15.),
        line_height: px(23.),
    },
    HeadingLevelMetrics {
        font_size: px(15.),
        line_height: px(23.),
    },
];
const INLINE_CODE_OUTSET: Pixels = px(5.);
const INLINE_CODE_HEIGHT: Pixels = px(20.);
const INLINE_CODE_PADDING: Pixels = px(5.);
const QUOTE_BAR_WIDTH: Pixels = px(2.);
const QUOTE_TEXT_GAP: Pixels = px(12.);
const TABLE_CELL_VERTICAL_PADDING: Pixels = px(6.);
const TABLE_COLUMN_GAP: Pixels = px(24.);
const TABLE_MIN_WRAP_WIDTH: Pixels = px(120.);
const TABLE_FIT_COLUMNS: usize = 4;
const TABLE_HEADER_FONT_SIZE: Pixels = px(13.);
const TABLE_HEADER_LINE_HEIGHT: Pixels = px(20.);
const LIST_MARKER_WIDTH: Pixels = px(24.);
const LIST_WIDE_MARKER_WIDTH: Pixels = px(32.);
const CODE_BLOCK_PADDING: CodeBlockPadding = CodeBlockPadding {
    horizontal: px(12.),
    vertical: px(8.),
};
const CODE_BLOCK_FOLD: CodeBlockFold = CodeBlockFold {
    fold_above_lines: 20,
    visible_lines: 16,
};

fn scaled_heading_metrics(scale: f32) -> [HeadingLevelMetrics; 6] {
    HEADING_LEVEL_METRICS.map(|metrics| HeadingLevelMetrics {
        font_size: metrics.font_size * scale,
        line_height: metrics.line_height * scale,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentText {
    Message,
    Body,
    /// Notes beside other text; the size of `LabelSize::Small`.
    Caption,
    /// Code and diffs, in the buffer font at its own size.
    Code,
    /// What a command printed, and the command of a question: a pixel smaller than code.
    Output,
}

impl AgentText {
    pub(crate) fn size(self, cx: &App) -> Pixels {
        let settings = ThemeSettings::get_global(cx);
        match self {
            Self::Message => TextSize::Ui.pixels(cx),
            Self::Body => TextSize::Default.pixels(cx),
            Self::Caption => TextSize::Small.pixels(cx),
            Self::Code => settings.buffer_font_size(cx),
            Self::Output => settings.buffer_font_size(cx) - px(1.),
        }
    }

    pub(crate) fn line_height(self, cx: &App) -> DefiniteLength {
        relative(self.line_height_ratio(cx))
    }

    /// The height of one line in whole pixels, for rows that all have the same height.
    pub(crate) fn row_height(self, cx: &App) -> Pixels {
        px((f32::from(self.size(cx)) * self.line_height_ratio(cx)).ceil())
    }

    fn line_height_ratio(self, cx: &App) -> f32 {
        match self {
            Self::Message => MESSAGE_LINE_HEIGHT,
            Self::Body => BODY_LINE_HEIGHT,
            Self::Caption => NOTE_LINE_HEIGHT,
            Self::Code => ThemeSettings::get_global(cx).buffer_line_height.value(),
            Self::Output => OUTPUT_LINE_HEIGHT,
        }
    }

    pub(crate) fn font(self, cx: &App) -> Font {
        let settings = ThemeSettings::get_global(cx);
        match self {
            Self::Message | Self::Body | Self::Caption => settings.ui_font.clone(),
            Self::Code | Self::Output => settings.buffer_font.clone(),
        }
    }

    /// The style for an editor drawn with this text.
    pub(crate) fn text_style(self, color: Hsla, cx: &App) -> TextStyle {
        let font = self.font(cx);
        TextStyle {
            color,
            font_family: font.family,
            font_features: font.features,
            font_fallbacks: font.fallbacks,
            font_weight: font.weight,
            font_style: font.style,
            font_size: self.size(cx).into(),
            line_height: self.line_height(cx),
            ..Default::default()
        }
    }

    fn refinement(self, cx: &App) -> TextStyleRefinement {
        let font = self.font(cx);
        TextStyleRefinement {
            font_family: Some(font.family),
            font_features: Some(font.features),
            font_fallbacks: font.fallbacks,
            font_weight: Some(font.weight),
            font_size: Some(self.size(cx).into()),
            line_height: Some(self.line_height(cx)),
            ..Default::default()
        }
    }

    /// How far one character of this text advances, for lines measured by their length.
    pub(crate) fn character_width(self, window: &Window, cx: &App) -> Pixels {
        let size = self.size(cx);
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&self.font(cx));
        // A font without a `0` is measured by its size, which is wider than any character.
        text_system.ch_advance(font_id, size).unwrap_or(size)
    }
}

pub(crate) trait StyledAgentText: Styled + Sized {
    fn agent_text(self, text: AgentText, cx: &App) -> Self {
        self.font(text.font(cx))
            .text_size(text.size(cx))
            .line_height(text.line_height(cx))
    }
}

impl<E: Styled> StyledAgentText for E {}

/// `editor` without a background of its own, for the fields and boxes text is typed in.
pub(crate) fn text_field(editor: &Entity<Editor>, text: AgentText, cx: &App) -> EditorElement {
    let (edit_count, row_text_styles) = match text {
        AgentText::Message => {
            let editor = editor.read(cx);
            let edit_count = editor.buffer().read(cx).read(cx).edit_count();
            let styles = match editor.cached_row_text_styles() {
                Some((cached, styles)) if *cached == edit_count => styles.clone(),
                _ => field_code::row_text_styles(&editor.text(cx), cx),
            };
            (edit_count, styles)
        }
        AgentText::Body | AgentText::Caption | AgentText::Code | AgentText::Output => {
            (0, Vec::new())
        }
    };
    let mut text_style = text.text_style(cx.theme().colors().text, cx);
    if row_text_styles.iter().any(Option::is_some) {
        let code = AgentText::Code.font(cx);
        text_style.font_family = code.family;
        text_style.font_features = code.features;
        text_style.font_fallbacks = code.fallbacks;
        text_style.font_weight = code.weight;
    }
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: text_style,
            placeholder_inset: crate::design::placeholder_inset(cx),
            row_text_styles: (edit_count, row_text_styles),
            ..Default::default()
        },
    )
}

/// What the agent or the user wrote, with the buttons of its code blocks.
pub(crate) fn answer_element(markdown: Entity<Markdown>, style: MarkdownStyle) -> MarkdownElement {
    MarkdownElement::new(markdown, style).code_block_renderer(CodeBlockRenderer::Default {
        copy_button_visibility: CopyButtonVisibility::VisibleOnHover,
        wrap_button_visibility: WrapButtonVisibility::VisibleOnHover,
        border: false,
    })
}

/// The style of what the agent writes: the preview's proportions, in the fonts and sizes of
/// [`AgentText`] instead of the preview's own settings. `body` is the text around its code.
pub(crate) fn markdown_style(body: AgentText, window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = MarkdownStyle::themed(MarkdownFont::Preview, window, cx);
    let body_size = body.size(cx);
    let scale = body_size / HEADING_REFERENCE_FONT_SIZE;
    let colors = cx.theme().colors();
    let link = ui::link_color(cx);
    let text_color = if body == AgentText::Message {
        crate::design::message_color(cx)
    } else {
        colors.text
    };
    style.soft_break_as_hard_break = true;
    style.base_text_style = body.text_style(text_color, cx);
    style.container_style.text.font_size = Some(body_size.into());
    style.paragraph_line_height = body.line_height(cx);
    style.paragraph_spacing = PARAGRAPH_SPACING;
    style.list_spacing = PARAGRAPH_SPACING;
    style.link.color = Some(link);
    style.link.background_color = None;
    style.link.underline = Some(UnderlineStyle {
        color: Some(link.opacity(0.5)),
        thickness: px(1.),
        wavy: false,
    });
    style.link_underline = LinkUnderline::OnHover;
    style.block_quote_bar_width = QUOTE_BAR_WIDTH;
    style.block_quote_text_gap = QUOTE_TEXT_GAP;
    style.block_quote_border_color = ui::light_fill(0.18, cx);
    style.block_quote_kind_colors = BlockQuoteKindColors {
        note: link,
        tip: cx.theme().status().created,
        important: cx.theme().status().modified,
        warning: ui::waiting_color(cx).color(cx),
        caution: ui::danger_color(cx),
    };
    style.table_columns_min_size = true;
    style.table_min_wrap_width = Some(TABLE_MIN_WRAP_WIDTH);
    style.table_fit_columns = TABLE_FIT_COLUMNS;
    style.container_style.text.white_space = Some(WhiteSpace::KeepTokens);
    style.table_cell_padding = point(px(0.), TABLE_CELL_VERTICAL_PADDING);
    style.table_outline_width = px(0.);
    style.table_cell_borders = false;
    style.table_row_stripes = false;
    style.table_header_background = Some(gpui::transparent_black());
    style.table_header_bottom_border_color = Some(ui::separator_color(cx));
    style.table_column_gap = TABLE_COLUMN_GAP;
    style.table_header_text_color = Some(colors.text_muted);
    style.table_header_font_size = Some(TABLE_HEADER_FONT_SIZE * scale);
    style.table_header_line_height = Some(TABLE_HEADER_LINE_HEIGHT * scale);
    style.table_header_font_weight = FontWeight::NORMAL;
    style.heading_border_color = None;
    style.heading.text.color = Some(text_color);
    style.heading_level_metrics = Some(scaled_heading_metrics(scale));
    style.heading_gap_before = Some(HEADING_GAP_BEFORE);
    style.heading_gap_after = Some(HEADING_GAP_AFTER);
    style.list_indent = px(0.);
    style.list_marker_width = Some(LIST_MARKER_WIDTH);
    style.list_wide_marker_width = Some(LIST_WIDE_MARKER_WIDTH);
    style.list_marker_color = Some(colors.text_muted);
    style.list_level_two_marker = Some(gpui::SharedString::new_static("\u{25e6}"));
    let inline_code = AgentText::Code.refinement(cx);
    style.inline_code.font_family = inline_code.font_family;
    style.inline_code.font_features = inline_code.font_features;
    style.inline_code.font_fallbacks = inline_code.font_fallbacks;
    style.inline_code.font_weight = inline_code.font_weight;
    style.inline_code.font_size = inline_code.font_size;
    style.inline_code_outset = INLINE_CODE_OUTSET;
    style.inline_code_height =
        Some(INLINE_CODE_HEIGHT * (AgentText::Code.size(cx) / INLINE_CODE_REFERENCE_FONT_SIZE));
    style.inline_code_padding = Some(INLINE_CODE_PADDING);
    style.code_block.text = AgentText::Code.refinement(cx);
    style.code_block.background = Some(ui::flat_card_fill(cx).into());
    style.code_block.border_color = Some(gpui::transparent_black());
    style.code_block.border_widths.top = Some(AbsoluteLength::Pixels(px(0.)));
    style.code_block.border_widths.left = Some(AbsoluteLength::Pixels(px(0.)));
    style.code_block.border_widths.right = Some(AbsoluteLength::Pixels(px(0.)));
    style.code_block.border_widths.bottom = Some(AbsoluteLength::Pixels(px(0.)));
    style.code_block.padding = gpui::EdgesRefinement {
        top: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            CODE_BLOCK_PADDING.vertical,
        ))),
        bottom: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            CODE_BLOCK_PADDING.vertical,
        ))),
        left: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            CODE_BLOCK_PADDING.horizontal,
        ))),
        right: Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(
            CODE_BLOCK_PADDING.horizontal,
        ))),
    };
    style.code_block_padding = Some(CODE_BLOCK_PADDING);
    style.code_block_fold = Some(CODE_BLOCK_FOLD);
    style.code_block.margin.top = Some(Length::Definite(PARAGRAPH_SPACING.into()));
    style.code_block.margin.bottom = Some(Length::Definite(PARAGRAPH_SPACING.into()));
    style.code_block.corner_radii = CornersRefinement {
        top_left: Some(GLASS_RADIUS_MEDIUM.into()),
        top_right: Some(GLASS_RADIUS_MEDIUM.into()),
        bottom_right: Some(GLASS_RADIUS_MEDIUM.into()),
        bottom_left: Some(GLASS_RADIUS_MEDIUM.into()),
    };
    if let Some(levels) = &mut style.heading_level_styles {
        for level in [
            &mut levels.h1,
            &mut levels.h2,
            &mut levels.h3,
            &mut levels.h4,
            &mut levels.h5,
            &mut levels.h6,
        ] {
            if let Some(level) = level
                && let Some(AbsoluteLength::Rems(size)) = level.font_size
            {
                // The preview sizes headings in rems of its own text.
                level.font_size = Some((body_size * size.0).into());
            }
        }
        if let Some(level) = &mut levels.h6 {
            level.color = None;
        }
    }
    style
}

#[cfg(test)]
mod tests;
