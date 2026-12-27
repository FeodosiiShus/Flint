//! The measures of a page that is read, such as Markdown opened as a preview. See "Reading" in
//! `design/planned/planned.md`.

use gpui::{Pixels, px};

/// The widest a line of text gets.
pub const READING_COLUMN_WIDTH: Pixels = px(720.);
/// What lies beside the text, and in a tab narrower than [`READING_NARROW_TAB_WIDTH`].
pub const READING_MARGIN: Pixels = px(32.);
pub const READING_NARROW_MARGIN: Pixels = px(16.);
pub const READING_NARROW_TAB_WIDTH: Pixels = px(816.);
/// How much of what is behind the page the surface under the text hides.
pub const READING_SURFACE_OPACITY: f32 = 0.94;
/// The sizes of headings 1 to 6, as a share of the size of the text.
pub const READING_HEADING_SCALE: [f32; 6] = [1.6, 1.33, 1.13, 1., 0.93, 0.93];
/// The room above and below a heading.
pub const READING_HEADING_GAPS: (Pixels, Pixels) = (px(24.), px(8.));
pub const READING_LARGE_HEADING_GAP: Pixels = px(28.);
pub const READING_INLINE_CODE_HEIGHT: Pixels = px(20.);
pub const READING_INLINE_CODE_RESERVE: Pixels = px(6.);
pub const READING_LINE_HEIGHT: f32 = 1.6;
pub const READING_BLOCK_GAP: Pixels = px(14.);
pub const READING_LIST_GAP: Pixels = px(6.);
pub const READING_CELL_PADDING_X: Pixels = px(12.);
pub const READING_CELL_PADDING_Y: Pixels = px(8.);
