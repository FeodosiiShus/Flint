//! The text styles of the agents window. Everything drawn in it takes its size, line height and
//! font from here, so the interface and buffer font settings reach all of it.

use editor::{Editor, EditorElement, EditorStyle};
use gpui::{
    AbsoluteLength, App, CornersRefinement, DefiniteLength, Entity, Font, FontWeight, Hsla, Length,
    Pixels, Styled, TextStyle, TextStyleRefinement, UnderlineStyle, Window, point, px, relative,
};
use markdown::{
    BlockQuoteKindColors, CodeBlockFold, CodeBlockPadding, HeadingLevelMetrics, LinkUnderline,
    MarkdownFont, MarkdownStyle,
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
const TABLE_HEADER_FONT_SIZE: Pixels = px(13.);
const TABLE_HEADER_LINE_HEIGHT: Pixels = px(20.);
const LIST_MARKER_WIDTH: Pixels = px(24.);
const CODE_BLOCK_PADDING: CodeBlockPadding = CodeBlockPadding {
    horizontal: px(12.),
    vertical: px(8.),
};
const CODE_BLOCK_FOLD: CodeBlockFold = CodeBlockFold {
    fold_above_lines: 20,
    visible_lines: 16,
};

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
    EditorElement::new(
        editor,
        EditorStyle {
            background: gpui::transparent_black(),
            local_player: cx.theme().players().local(),
            text: text.text_style(cx.theme().colors().text, cx),
            placeholder_inset: crate::design::placeholder_inset(cx),
            ..Default::default()
        },
    )
}

/// The style of what the agent writes: the preview's proportions, in the fonts and sizes of
/// [`AgentText`] instead of the preview's own settings. `body` is the text around its code.
pub(crate) fn markdown_style(body: AgentText, window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = MarkdownStyle::themed(MarkdownFont::Preview, window, cx);
    let body_size = body.size(cx);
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
    style.table_cell_padding = point(px(0.), TABLE_CELL_VERTICAL_PADDING);
    style.table_outline_width = px(0.);
    style.table_cell_borders = false;
    style.table_row_stripes = false;
    style.table_header_background = Some(gpui::transparent_black());
    style.table_header_bottom_border_color = Some(ui::separator_color(cx));
    style.table_column_gap = TABLE_COLUMN_GAP;
    style.table_header_text_color = Some(colors.text_muted);
    style.table_header_font_size = Some(TABLE_HEADER_FONT_SIZE);
    style.table_header_line_height = Some(TABLE_HEADER_LINE_HEIGHT);
    style.table_header_font_weight = FontWeight::NORMAL;
    style.heading_border_color = None;
    style.heading.text.color = Some(text_color);
    style.heading_level_metrics = Some(HEADING_LEVEL_METRICS);
    style.heading_gap_before = Some(HEADING_GAP_BEFORE);
    style.heading_gap_after = Some(HEADING_GAP_AFTER);
    style.list_indent = px(0.);
    style.list_marker_width = Some(LIST_MARKER_WIDTH);
    style.list_marker_color = Some(colors.text_muted);
    style.list_level_two_marker = Some(gpui::SharedString::new_static("\u{25e6}"));
    let inline_code = AgentText::Code.refinement(cx);
    style.inline_code.font_family = inline_code.font_family;
    style.inline_code.font_features = inline_code.font_features;
    style.inline_code.font_fallbacks = inline_code.font_fallbacks;
    style.inline_code.font_weight = inline_code.font_weight;
    style.inline_code.font_size = inline_code.font_size;
    style.inline_code_outset = INLINE_CODE_OUTSET;
    style.inline_code_height = Some(INLINE_CODE_HEIGHT);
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
mod tests {
    use super::*;
    use gpui::{
        AppContext as _, Background, Bounds, Context, Empty, InteractiveElement as _, IntoElement,
        Modifiers, ParentElement as _, Render, Subscription, TestAppContext, UpdateGlobal as _,
        VisualTestContext, div, point, size,
    };
    use markdown::{Markdown, MarkdownElement};
    use settings::SettingsStore;
    use std::path::{Path, PathBuf};

    struct EmptyWindow;

    impl Render for EmptyWindow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    fn set_fonts(cx: &mut App, ui: (&str, f32), buffer: (&str, f32)) {
        SettingsStore::update_global(cx, |store, cx| {
            store.update_user_settings(cx, |settings| {
                settings.theme.ui_font_family = Some(settings::FontFamilyName(ui.0.into()));
                settings.theme.ui_font_size = Some(ui.1.into());
                settings.theme.buffer_font_family = Some(settings::FontFamilyName(buffer.0.into()));
                settings.theme.buffer_font_size = Some(buffer.1.into());
            });
        });
    }

    #[gpui::test]
    fn the_font_settings_reach_every_text_style(cx: &mut TestAppContext) {
        cx.update(|cx| {
            workspace::AppState::test(cx);
        });
        let (_, cx) = cx.add_window_view(|_, _| EmptyWindow);
        cx.update(|window, cx| {
            let measure = |ui: (&str, f32), buffer: (&str, f32), cx: &mut App| {
                set_fonts(cx, ui, buffer);
                let ui_font = ui.0;
                let buffer_font = buffer.0;
                for text in [AgentText::Body, AgentText::Caption] {
                    assert_eq!(text.font(cx).family.as_ref(), ui_font, "{text:?}");
                }
                assert_eq!(AgentText::Code.font(cx).family.as_ref(), buffer_font);
                let body = AgentText::Body.size(cx);
                assert_eq!(body, TextSize::Default.pixels(cx), "as every label");
                assert_eq!(AgentText::Code.size(cx), px(buffer.1));

                let markdown = markdown_style(AgentText::Body, window, cx);
                assert_eq!(markdown.base_text_style.font_family.as_ref(), ui_font);
                assert_eq!(markdown.base_text_style.font_size, body.into());
                assert_eq!(
                    markdown.code_block.text.font_family.as_deref(),
                    Some(buffer_font)
                );
                assert_eq!(
                    markdown.code_block.text.font_size,
                    Some(px(buffer.1).into())
                );
                assert_eq!(
                    markdown.inline_code.font_family.as_deref(),
                    Some(buffer_font)
                );
                assert_eq!(markdown.inline_code.font_size, Some(px(buffer.1).into()));
                let heading = markdown
                    .heading_level_styles
                    .and_then(|levels| levels.h1)
                    .and_then(|level| level.font_size)
                    .expect("a heading size");
                let AbsoluteLength::Pixels(heading) = heading else {
                    panic!("headings follow the body size, not the window's rem: {heading:?}");
                };
                assert!(heading > body);
                [
                    AgentText::Body.size(cx),
                    AgentText::Caption.size(cx),
                    heading,
                    AgentText::Code.size(cx),
                    AgentText::Code.row_height(cx),
                ]
            };
            let small = measure(("Zed Sans", 14.), ("Zed Mono", 12.), cx);
            let large = measure(("Lilex", 20.), ("IBM Plex Sans", 18.), cx);
            for (small, large) in small.into_iter().zip(large) {
                assert!(large > small, "{small:?} did not grow: {large:?}");
            }
        });
    }

    const ANSWER_INSET: Pixels = px(16.);
    const ANSWER_WIDTH: Pixels = px(768.);

    struct AnswerView {
        markdown: Entity<Markdown>,
        _subscription: Subscription,
    }

    impl AnswerView {
        fn new(markdown: Entity<Markdown>, cx: &mut Context<Self>) -> Self {
            let subscription = cx.observe(&markdown, |_, _, cx| cx.notify());
            Self {
                markdown,
                _subscription: subscription,
            }
        }
    }

    impl Render for AnswerView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            window.set_rem_size(px(15.));
            let style = markdown_style(AgentText::Message, window, cx);
            div().w(ANSWER_WIDTH).flex_none().px(ANSWER_INSET).child(
                div()
                    .debug_selector(|| "answer-column".into())
                    .w_full()
                    .min_w_0()
                    .child(MarkdownElement::new(self.markdown.clone(), style)),
            )
        }
    }

    fn init_answer(cx: &mut TestAppContext) {
        cx.update(|cx| {
            workspace::AppState::test(cx);
        });
        cx.update(|cx| {
            set_fonts(cx, ("Zed Sans", 15.), ("Zed Mono", 13.));
            SettingsStore::update_global(cx, |store, cx| {
                store.update_user_settings(cx, |settings| {
                    settings.theme.buffer_line_height =
                        Some(settings::BufferLineHeight::Custom(22. / 13.));
                });
            });
        });
        cx.run_until_parked();
    }

    fn answer(cx: &mut TestAppContext, source: &str) -> Entity<Markdown> {
        init_answer(cx);
        let source = source.to_string();
        cx.new(|cx| Markdown::new(source.into(), None, None, cx))
    }

    fn answer_view(
        markdown: Entity<Markdown>,
    ) -> impl FnOnce(&mut Window, &mut Context<AnswerView>) -> AnswerView {
        move |_, cx| AnswerView::new(markdown, cx)
    }

    fn show_answer(markdown: Entity<Markdown>, cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (_, cx) = cx.add_window_view(answer_view(markdown));
        cx.simulate_resize(size(px(900.), px(1200.)));
        cx.run_until_parked();
        cx
    }

    fn selector_bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
        cx.debug_bounds_with_prefix(selector)
            .into_iter()
            .find(|(name, _)| name == selector)
            .map(|(_, bounds)| bounds)
            .unwrap_or_else(|| panic!("{selector} is painted"))
    }

    fn unscaled_bounds(bounds: Bounds<gpui::ScaledPixels>, scale_factor: f32) -> Bounds<Pixels> {
        Bounds::new(
            point(
                px(bounds.origin.x.as_f32() / scale_factor),
                px(bounds.origin.y.as_f32() / scale_factor),
            ),
            size(
                px(bounds.size.width.as_f32() / scale_factor),
                px(bounds.size.height.as_f32() / scale_factor),
            ),
        )
    }

    #[track_caller]
    fn assert_close(actual: Pixels, expected: Pixels, what: &str) {
        assert!(
            (actual.as_f32() - expected.as_f32()).abs() <= 0.5,
            "{what}: {actual:?} is not {expected:?}"
        );
    }

    fn answer_style(cx: &mut VisualTestContext) -> MarkdownStyle {
        cx.update(|window, cx| markdown_style(AgentText::Message, window, cx))
    }

    fn code_block_inner_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
        cx.debug_bounds_with_prefix("markdown-code-block-")
            .into_iter()
            .find(|(name, _)| !name.starts_with("markdown-code-block-fold-"))
            .map(|(_, bounds)| bounds)
            .expect("the code block")
    }

    fn code_block_bounds(
        cx: &mut VisualTestContext,
        fill: Hsla,
        inner: Bounds<Pixels>,
    ) -> (Bounds<Pixels>, Pixels, Pixels, Pixels, Pixels) {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let quad = window
                .painted_quads()
                .into_iter()
                .find(|quad| {
                    let bounds = unscaled_bounds(quad.bounds, scale);
                    quad.background == Background::from(fill)
                        && bounds.intersects(&inner)
                        && bounds.size.width > px(500.)
                })
                .expect("the code block fill is painted");
            let bounds = unscaled_bounds(quad.bounds, scale);
            let edge = |width: gpui::ScaledPixels| px(width.as_f32() / scale);
            (
                bounds,
                edge(quad.border_widths.left),
                edge(quad.border_widths.top),
                edge(quad.border_widths.right),
                edge(quad.border_widths.bottom),
            )
        })
    }

    fn long_code_source(lines: usize) -> String {
        let body = (1..=lines)
            .map(|line| format!("let line_{line} = {line};"))
            .collect::<Vec<_>>()
            .join("\n");
        format!("```\n{body}\n```\n")
    }

    #[gpui::test]
    fn an_answer_heading_measures_its_line_and_gaps(cx: &mut TestAppContext) {
        let source = "## Safe updates\n\nThese build on all three systems.\n\n### Checks\n\nThe build and the tests.\n\nAnother paragraph after.";
        let markdown = answer(cx, source);
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(
            style.heading_level_metrics,
            Some([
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
            ])
        );
        assert_eq!(style.heading_gap_before, Some(px(20.)));
        assert_eq!(style.heading_gap_after, Some(px(8.)));
        assert_eq!(style.heading_border_color, None);
        assert_eq!(style.paragraph_spacing, px(12.));

        let column = selector_bounds(cx, "answer-column");
        let first = selector_bounds(
            cx,
            &format!(
                "markdown-heading-{}",
                source.find("## ").expect("first heading")
            ),
        );
        let first_body = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source.find("These build").expect("first paragraph")
            ),
        );
        let second = selector_bounds(
            cx,
            &format!(
                "markdown-heading-{}",
                source.find("### ").expect("second heading")
            ),
        );
        let second_body = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source.find("The build").expect("second paragraph")
            ),
        );
        let third_body = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source.find("Another paragraph").expect("third paragraph")
            ),
        );

        assert_close(
            first.top(),
            column.top(),
            "the first heading starts the answer",
        );
        assert_close(first.size.height, px(26.), "the second level line");
        assert_close(first_body.top() - first.bottom(), px(8.), "below a heading");
        assert_close(
            second.top() - first_body.bottom(),
            px(20.),
            "above a heading",
        );
        assert_close(second.size.height, px(24.), "the third level line");
        assert_close(
            second_body.top() - second.bottom(),
            px(8.),
            "below the next heading",
        );
        assert_close(
            third_body.top() - second_body.bottom(),
            px(12.),
            "between paragraphs",
        );
    }

    #[gpui::test]
    fn an_answer_table_has_an_open_head_and_rows(cx: &mut TestAppContext) {
        let source = "| Crate | Files |\n| --- | ---: |\n| cocoa | 1 |\n\nAfter the table.";
        let markdown = answer(cx, source);
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(style.table_outline_width, px(0.));
        assert!(!style.table_cell_borders);
        assert!(!style.table_row_stripes);
        assert_eq!(
            style.table_header_background,
            Some(gpui::transparent_black())
        );
        assert_eq!(style.table_column_gap, px(24.));
        assert_eq!(style.table_header_font_size, Some(px(13.)));
        assert_eq!(style.table_header_line_height, Some(px(20.)));
        assert_eq!(style.table_header_font_weight, FontWeight::NORMAL);
        assert_eq!(style.table_cell_padding, point(px(0.), px(6.)));

        let table = selector_bounds(cx, "markdown_table");
        let head = selector_bounds(cx, "markdown_table_header_cell_0");
        let head_0 = selector_bounds(cx, "markdown_table_header_content_0");
        let head_1 = selector_bounds(cx, "markdown_table_header_content_1");
        let row = selector_bounds(cx, "markdown_table_cell_0_0");
        let after = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source
                    .find("After the table")
                    .expect("paragraph after the table")
            ),
        );

        assert_close(
            head_0.left(),
            table.left(),
            "the first letter at the answer edge",
        );
        assert_close(head_1.left() - head_0.right(), px(24.), "between columns");
        assert_close(head.size.height, px(32.), "the head height");
        assert_close(row.size.height, px(35.), "the row height");
        assert_close(row.top(), head.bottom(), "the row under the head");
        assert_close(after.top() - table.bottom(), px(12.), "below the table");

        cx.update(|window, cx| {
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let separator = ui::separator_color(cx);
            let title_bar = cx.theme().colors().title_bar_background;
            let panel = cx.theme().colors().panel_background;
            let border = cx.theme().colors().border;
            for quad in quads {
                let bounds = unscaled_bounds(quad.bounds, scale);
                if !bounds.intersects(&table) {
                    continue;
                }
                assert!(
                    quad.background != Background::from(title_bar),
                    "no fill in the head"
                );
                assert!(
                    quad.background != Background::from(panel),
                    "no stripe in the rows"
                );
                assert!(
                    !(quad.border_color == border
                        && (quad.border_widths.left.as_f32() > 0.
                            || quad.border_widths.top.as_f32() > 0.
                            || quad.border_widths.right.as_f32() > 0.
                            || quad.border_widths.bottom.as_f32() > 0.)),
                    "no cell borders"
                );
            }
            assert!(
                window.painted_quads().iter().any(|quad| {
                    let bounds = unscaled_bounds(quad.bounds, scale);
                    quad.border_color == separator
                        && bounds.intersects(&head)
                        && (quad.border_widths.bottom.as_f32() / scale - 1.).abs() <= 0.1
                }),
                "a line under the heading"
            );
        });
    }

    #[gpui::test]
    fn an_answer_list_marks_two_levels(cx: &mut TestAppContext) {
        let source = "- first\n- second\n  - nested\n\nAfter the list.";
        let markdown = answer(cx, source);
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(style.list_indent, px(0.));
        assert_eq!(style.list_marker_width, Some(px(24.)));
        assert_eq!(style.list_level_two_marker.as_deref(), Some("\u{25e6}"));
        let muted = cx.update(|_, cx| cx.theme().colors().text_muted);
        assert_eq!(style.list_marker_color, Some(muted));

        let column = selector_bounds(cx, "answer-column");
        let items = cx.debug_bounds_with_prefix("markdown-list-item-");
        let markers = cx.debug_bounds_with_prefix("markdown-list-marker-");
        assert_eq!(items.len(), 3);
        assert_eq!(markers.len(), 3);

        let mut outer = items
            .iter()
            .filter(|(_, bounds)| (bounds.left().as_f32() - column.left().as_f32()).abs() <= 0.5)
            .map(|(_, bounds)| *bounds)
            .collect::<Vec<_>>();
        outer.sort_by(|left, right| left.top().as_f32().total_cmp(&right.top().as_f32()));
        assert_eq!(outer.len(), 2);
        let nested = items
            .iter()
            .map(|(_, bounds)| *bounds)
            .find(|bounds| (bounds.left().as_f32() - column.left().as_f32() - 24.).abs() <= 0.5)
            .expect("a nested item");
        for (_, marker) in &markers {
            assert_close(marker.size.width, px(24.), "the mark place");
            assert_close(marker.size.height, px(23.), "the mark line");
        }
        assert_close(outer[1].top() - outer[0].bottom(), px(4.), "between points");
        assert_close(
            nested.left() - column.left(),
            px(24.),
            "a list inside a list",
        );
        let list_bottom = items
            .iter()
            .map(|(_, bounds)| bounds.bottom().as_f32())
            .fold(f32::MIN, f32::max);
        let after = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source
                    .find("After the list")
                    .expect("paragraph after the list")
            ),
        );
        assert_close(after.top() - px(list_bottom), px(12.), "the list's room");
    }

    #[gpui::test]
    fn an_answer_quote_has_a_thin_bar_and_indented_text(cx: &mut TestAppContext) {
        let source = "The notes say:\n\n> The type is no longer copied.\n";
        let markdown = answer(cx, source);
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(style.block_quote_bar_width, px(2.));
        assert_eq!(style.block_quote_text_gap, px(12.));
        let (muted, bar_color) =
            cx.update(|_, cx| (cx.theme().colors().text_muted, ui::light_fill(0.18, cx)));
        assert_eq!(style.block_quote.color, Some(muted));
        assert_eq!(style.block_quote_border_color, bar_color);

        let quotes = cx.debug_bounds_with_prefix("markdown-quote-");
        assert_eq!(quotes.len(), 1);
        let quote = quotes[0].1;
        let intro = selector_bounds(cx, "markdown-paragraph-0");
        let quoted = selector_bounds(
            cx,
            &format!(
                "markdown-paragraph-{}",
                source.find("The type").expect("quoted paragraph")
            ),
        );
        assert_close(quote.top() - intro.bottom(), px(12.), "above the quote");
        assert_close(
            quoted.left() - quote.left(),
            px(14.),
            "the text beside the bar",
        );
        assert_close(quote.size.height, px(23.), "the quote line");
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let quad = window
                .painted_quads()
                .into_iter()
                .find(|quad| {
                    let bounds = unscaled_bounds(quad.bounds, scale);
                    (bounds.origin.x.as_f32() - quote.origin.x.as_f32()).abs() <= 0.5
                        && (bounds.origin.y.as_f32() - quote.origin.y.as_f32()).abs() <= 0.5
                        && quad.border_widths.left.as_f32() > 0.
                })
                .expect("the quote bar is painted");
            assert_close(
                px(quad.border_widths.left.as_f32() / scale),
                px(2.),
                "the bar width",
            );
            assert!(quad.border_color == bar_color);
        });
    }

    #[gpui::test]
    fn an_answer_code_block_has_its_padding(cx: &mut TestAppContext) {
        let markdown = answer(cx, "```\nfn main() {}\n```\n");
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(style.code_block_padding, Some(CODE_BLOCK_PADDING));
        assert_eq!(style.code_block_fold, Some(CODE_BLOCK_FOLD));

        let column = selector_bounds(cx, "answer-column");
        let inner = code_block_inner_bounds(cx);
        let fill = cx.update(|_, cx| ui::flat_card_fill(cx));
        let (outer, left, top, right, bottom) = code_block_bounds(cx, fill, inner);
        assert_close(outer.size.width, column.size.width, "the code block width");
        assert_close(outer.size.height, px(38.), "the code block with one line");
        assert_close(inner.size.height, px(22.), "the code line");
        assert_close(left, px(0.), "no border on the left");
        assert_close(top, px(0.), "no border above");
        assert_close(right, px(0.), "no border on the right");
        assert_close(bottom, px(0.), "no border below");
        assert_close(inner.left() - outer.left(), px(12.), "the left padding");
        assert_close(outer.right() - inner.right(), px(12.), "the right padding");
        assert_close(inner.top() - outer.top(), px(8.), "the top padding");
        assert_close(
            outer.bottom() - inner.bottom(),
            px(8.),
            "the bottom padding",
        );
    }

    #[gpui::test]
    fn an_answer_long_code_block_folds_once_it_is_whole(cx: &mut TestAppContext) {
        let markdown = answer(cx, &long_code_source(43));
        cx.update(|cx| markdown.update(cx, |markdown, cx| markdown.set_streaming(true, cx)));
        let cx = show_answer(markdown.clone(), cx);

        let streaming_inner = code_block_inner_bounds(cx);
        assert!(
            cx.debug_bounds_with_prefix("markdown-code-block-fold-")
                .is_empty(),
            "a streaming answer does not fold"
        );
        assert_close(
            streaming_inner.size.height,
            px(43. * 22.),
            "the streaming lines",
        );

        cx.update(|_, cx| {
            markdown.update(cx, |markdown, cx| {
                markdown.set_streaming(false, cx);
                cx.notify();
            });
        });
        cx.run_until_parked();

        let folds = cx.debug_bounds_with_prefix("markdown-code-block-fold-");
        assert_eq!(folds.len(), 1);
        let fold = folds[0].1;
        assert_close(fold.size.height, px(28.), "the fold row");
        let folded_inner = code_block_inner_bounds(cx);
        assert_close(folded_inner.size.height, px(16. * 22.), "the folded lines");

        cx.simulate_click(fold.center(), Modifiers::default());
        cx.run_until_parked();
        let expanded_inner = code_block_inner_bounds(cx);
        assert_close(
            expanded_inner.size.height,
            px(43. * 22.),
            "the opened lines",
        );
        assert_eq!(
            cx.debug_bounds_with_prefix("markdown-code-block-fold-")
                .len(),
            1
        );
    }

    #[gpui::test]
    fn an_answer_link_underlines_only_under_the_mouse(cx: &mut TestAppContext) {
        let source = "[release notes](https://zed.dev)\n";
        let markdown = answer(cx, source);
        let cx = show_answer(markdown, cx);

        let style = answer_style(cx);
        assert_eq!(style.link_underline, LinkUnderline::OnHover);
        assert!(style.link.background_color.is_none());
        assert!(style.link.underline.is_some());
        let link_color = cx.update(|_, cx| ui::link_color(cx).opacity(0.5));

        cx.update(|window, _| {
            assert!(
                window.painted_underlines().is_empty(),
                "a link has no line at rest"
            );
        });
        let column = selector_bounds(cx, "answer-column");
        cx.simulate_mouse_move(
            point(column.left() + px(8.), px(11.)),
            None,
            Modifiers::default(),
        );
        cx.run_until_parked();
        cx.update(|window, _| {
            let underlines = window.painted_underlines();
            assert_eq!(underlines.len(), 1, "the line under the mouse");
            assert!(underlines[0].color == link_color);
        });
        cx.simulate_mouse_move(point(px(500.), px(500.)), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, _| {
            assert!(
                window.painted_underlines().is_empty(),
                "the line goes away with the mouse"
            );
        });
    }

    fn rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).expect("the crate's sources") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                rust_sources(&path, sources);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }

    /// The text sizes a line sets by itself, which ignore the font settings.
    fn fixed_text_size(line: &str) -> Option<&'static str> {
        let line = line.trim_start();
        if line.starts_with("//") {
            return None;
        }
        [
            ".text_size(px(",
            ".text_size(rems(",
            "font_size: px(",
            "font_size: rems(",
            "font_size: Some(px(",
            "font_size: Some(rems(",
            ".text_xs()",
            ".text_sm()",
            ".text_base()",
            ".text_lg()",
            ".text_xl()",
            ".text_2xl()",
            ".text_3xl()",
            "GLASS_TEXT_SIZE",
            "GLASS_LINE_HEIGHT",
        ]
        .into_iter()
        .find(|fixed| line.contains(fixed))
    }

    #[test]
    fn no_source_sets_a_text_size_of_its_own() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut sources = Vec::new();
        rust_sources(&root, &mut sources);
        assert!(sources.len() > 10, "the sources are found");
        let mut found = Vec::new();
        for path in sources {
            if path.ends_with("text_style.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source file");
            for (index, line) in text.lines().enumerate() {
                if let Some(fixed) = fixed_text_size(line) {
                    found.push(format!("{}:{}: {fixed}", path.display(), index + 1));
                }
            }
        }
        assert!(
            found.is_empty(),
            "take text sizes from `text_style::AgentText`:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn the_scan_finds_fixed_text_sizes() {
        for line in [
            "        .text_size(px(13.))",
            "font_size: px(13.).into(),",
            ".text_xs()",
        ] {
            assert!(fixed_text_size(line).is_some(), "{line}");
        }
        for line in ["// .text_xs()", ".text_size(AgentText::Code.size(cx))"] {
            assert!(fixed_text_size(line).is_none(), "{line}");
        }
    }
}
