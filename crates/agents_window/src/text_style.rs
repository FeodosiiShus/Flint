//! The text styles of the agents window. Everything drawn in it takes its size, line height and
//! font from here, so the interface and buffer font settings reach all of it.

use editor::{Editor, EditorElement, EditorStyle};
use gpui::{
    AbsoluteLength, App, CornersRefinement, DefiniteLength, Entity, Font, Hsla, Pixels, Styled,
    TextStyle, TextStyleRefinement, Window, px, relative,
};
use markdown::{MarkdownFont, MarkdownStyle};
use settings::Settings as _;
use theme::ActiveTheme as _;
use theme_settings::ThemeSettings;
use ui::{GLASS_RADIUS_MEDIUM, TextSize};

const MESSAGE_LINE_HEIGHT: f32 = 1.53;
const BODY_LINE_HEIGHT: f32 = 1.5;
/// The line height of short notes and single-line fields.
const NOTE_LINE_HEIGHT: f32 = 1.4;
const OUTPUT_LINE_HEIGHT: f32 = 1.55;
const INLINE_CODE_OUTSET: Pixels = px(2.5);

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
    style.soft_break_as_hard_break = true;
    style.link.color = Some(crate::design::link_color(cx));
    let text_color = if body == AgentText::Message {
        crate::design::message_color(cx)
    } else {
        cx.theme().colors().text
    };
    style.base_text_style = body.text_style(text_color, cx);
    style.container_style.text.font_size = Some(body_size.into());
    style.paragraph_line_height = body.line_height(cx);
    style.code_block.text = AgentText::Code.refinement(cx);
    style.code_block.background = Some(ui::flat_card_fill(cx).into());
    style.code_block.border_color = Some(gpui::transparent_black());
    style.code_block.corner_radii = CornersRefinement {
        top_left: Some(GLASS_RADIUS_MEDIUM.into()),
        top_right: Some(GLASS_RADIUS_MEDIUM.into()),
        bottom_right: Some(GLASS_RADIUS_MEDIUM.into()),
        bottom_left: Some(GLASS_RADIUS_MEDIUM.into()),
    };
    let inline_code = AgentText::Code.refinement(cx);
    style.inline_code.font_family = inline_code.font_family;
    style.inline_code.font_features = inline_code.font_features;
    style.inline_code.font_fallbacks = inline_code.font_fallbacks;
    style.inline_code.font_weight = inline_code.font_weight;
    style.inline_code.font_size = inline_code.font_size;
    style.inline_code_outset = INLINE_CODE_OUTSET;
    if let Some(levels) = &mut style.heading_level_styles {
        for level in [
            &mut levels.h1,
            &mut levels.h2,
            &mut levels.h3,
            &mut levels.h4,
            &mut levels.h5,
            &mut levels.h6,
        ] {
            // The preview sizes headings in rems of its own text.
            if let Some(level) = level
                && let Some(AbsoluteLength::Rems(size)) = level.font_size
            {
                level.font_size = Some((body_size * size.0).into());
            }
        }
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Empty, IntoElement, Render, TestAppContext, UpdateGlobal as _};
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
