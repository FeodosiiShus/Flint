use std::sync::Arc;

use gpui::{HighlightStyle, Hsla, Pixels, TextStyle};
use theme::{PlayerColor, StatusColors, SyntaxTheme};

#[derive(Clone)]
pub struct EditorStyle {
    pub background: Hsla,
    pub border: Hsla,
    pub local_player: PlayerColor,
    pub text: TextStyle,
    pub scrollbar_width: Pixels,
    pub syntax: Arc<SyntaxTheme>,
    pub status: StatusColors,
    pub inlay_hints_style: HighlightStyle,
    pub unnecessary_code_fade: f32,
    pub show_underlines: bool,
    /// How far right of the caret an empty editor's placeholder starts, so that the caret doesn't
    /// cover its first letter.
    pub placeholder_inset: Pixels,
}

impl Default for EditorStyle {
    fn default() -> Self {
        static NONE_SYNTAX: std::sync::LazyLock<Arc<SyntaxTheme>> =
            std::sync::LazyLock::new(|| Arc::new(SyntaxTheme::default()));
        // Views build a style on every render, and these colors are parsed from their hex codes.
        static DARK_STATUS: std::sync::LazyLock<StatusColors> =
            std::sync::LazyLock::new(StatusColors::dark);
        Self {
            background: Hsla::default(),
            border: Hsla::default(),
            local_player: PlayerColor::default(),
            text: TextStyle::default(),
            scrollbar_width: Pixels::default(),
            syntax: NONE_SYNTAX.clone(),
            // HACK: Status colors don't have a real default.
            // We should look into removing the status colors from the editor
            // style and retrieve them directly from the theme.
            status: DARK_STATUS.clone(),
            inlay_hints_style: HighlightStyle::default(),
            unnecessary_code_fade: Default::default(),
            show_underlines: true,
            placeholder_inset: Pixels::ZERO,
        }
    }
}
