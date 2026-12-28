//! The measures of a page that is read, such as Markdown opened as a preview.

use gpui::{Pixels, px};

/// The widest a line of text gets.
pub const READING_COLUMN_WIDTH: Pixels = px(720.);
/// What lies beside the text, and in a tab narrower than [`READING_NARROW_TAB_WIDTH`].
pub const READING_MARGIN: Pixels = px(32.);
pub const READING_NARROW_MARGIN: Pixels = px(16.);
pub const READING_NARROW_TAB_WIDTH: Pixels = px(816.);
pub const READING_SHEET_RADIUS: Pixels = px(10.);
/// How much of what is behind the page the surface under the text hides.
pub const READING_SURFACE_OPACITY: f32 = 0.94;
/// The sizes of headings 1 to 6, as a share of the size of the text.
pub const READING_HEADING_SCALE: [f32; 6] = [
    22. / 15.,
    18. / 15.,
    16. / 15.,
    14. / 15.,
    13. / 15.,
    13. / 15.,
];
/// The room above and below a heading.
pub const READING_HEADING_GAPS: (Pixels, Pixels) = (px(24.), px(8.));
pub const READING_LARGE_HEADING_GAP: Pixels = px(28.);
pub const READING_INLINE_CODE_HEIGHT: Pixels = px(20.);
pub const READING_INLINE_CODE_RESERVE: Pixels = px(6.);
pub const READING_LINE_HEIGHT: f32 = 23. / 15.;
pub const READING_BLOCK_GAP: Pixels = px(12.);
pub const READING_LIST_GAP: Pixels = px(6.);
pub const READING_CELL_PADDING_X: Pixels = px(12.);
pub const READING_CELL_PADDING_Y: Pixels = px(8.);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_are_22_18_16_14_13_and_13_at_fifteen() {
        let expected = [22., 18., 16., 14., 13., 13.];
        for (heading, expected) in READING_HEADING_SCALE.into_iter().zip(expected) {
            assert!((heading * 15. - expected).abs() < 1e-4);
        }
    }

    #[test]
    fn lines_and_blocks_follow_the_page_measures() {
        assert!((f32::from(px(15.)) * READING_LINE_HEIGHT - 23.).abs() < 1e-4);
        assert_eq!(READING_BLOCK_GAP, px(12.));
        assert_eq!(READING_SHEET_RADIUS, px(10.));
    }
}
