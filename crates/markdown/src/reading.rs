use gpui::{Hsla, Pixels};

#[derive(Clone)]
pub struct ReadingTable {
    pub separator_color: Hsla,
    pub header_fill: Hsla,
    pub header_text_color: Option<Hsla>,
    pub corner_radius: Pixels,
    /// Columns are as wide as their longest cell. In a narrower pane long text wraps, but not
    /// narrower than this; then the table scrolls sideways.
    pub min_wrap_width: Option<Pixels>,
}

#[derive(Clone)]
pub struct ReadingBlockQuote {
    pub quote_fill: Hsla,
    pub fill_opacity: f32,
    pub important_fill_opacity: f32,
    pub corner_radius: Pixels,
    pub padding: Pixels,
    pub margin: Pixels,
    pub callout_gap: Pixels,
    pub quote_gap: Pixels,
}

#[derive(Clone)]
pub struct ReadingStyle {
    pub list_indent: Pixels,
    pub list_item_spacing: Pixels,
    pub list_marker_width: Pixels,
    pub list_wide_marker_width: Pixels,
    pub table: ReadingTable,
    pub block_quote: ReadingBlockQuote,
    pub image_spacing: Pixels,
    pub rule_spacing: Pixels,
    pub heading_spacing: Pixels,
    pub large_heading_spacing: Pixels,
    pub after_heading_spacing: Pixels,
    pub code_spacing: Pixels,
    pub inline_code_padding: Pixels,
    pub inline_code_height: Pixels,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadingBlockKind {
    Paragraph,
    Heading,
    HeadingLarge,
    Image,
    Rule,
    Table,
    List,
    BoxQuote,
    Code,
}
