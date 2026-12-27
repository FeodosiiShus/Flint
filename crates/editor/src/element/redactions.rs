use super::{EditorElement, EditorLayout};
use crate::{DisplayPoint, DisplayRow};
use gpui::{Pixels, Window};
use std::ops::Range;

const REDACTED: char = '•';

impl EditorElement {
    pub(super) fn paint_redactions(&mut self, layout: &EditorLayout, window: &mut Window) {
        if layout.redacted_ranges.is_empty() {
            return;
        }

        let line_end_overshoot = layout.line_end_overshoot();

        // A softer than perfect black
        let redaction_color = gpui::rgb(0x0e1111);

        window.paint_layer(layout.position_map.text_hitbox.bounds, |window| {
            for range in layout.redacted_ranges.iter() {
                self.paint_highlighted_range(
                    range.clone(),
                    true,
                    redaction_color.into(),
                    Pixels::ZERO,
                    line_end_overshoot,
                    layout,
                    window,
                );
            }
        });
    }
}

/// Replaces what is blacked out on the screen, such as the values in a private file.
pub(super) fn without_redacted(
    line: String,
    row: DisplayRow,
    redacted_ranges: &[Range<DisplayPoint>],
) -> String {
    let is_redacted = |column: usize| {
        redacted_ranges.iter().any(|range| {
            let point = DisplayPoint::new(row, column as u32);
            range.start <= point && point < range.end
        })
    };
    if redacted_ranges
        .iter()
        .all(|range| row < range.start.row() || range.end.row() < row)
    {
        return line;
    }
    line.char_indices()
        .map(|(column, character)| {
            if is_redacted(column) {
                REDACTED
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::without_redacted;
    use crate::{DisplayPoint, DisplayRow};

    #[test]
    fn redacted_values_are_replaced() {
        let point = |row, column| DisplayPoint::new(DisplayRow(row), column);
        let ranges = [point(1, 4)..point(1, 11), point(2, 5)..point(3, 2)];
        let redact = |line: &str, row| without_redacted(line.into(), DisplayRow(row), &ranges);
        assert_eq!(redact("KEY=secret", 0), "KEY=secret");
        assert_eq!(redact("KEY=sécret # note", 1), "KEY=•••••• # note");
        assert_eq!(redact("PEM=\"begin", 2), "PEM=\"•••••");
        assert_eq!(redact("ab\"", 3), "••\"");
    }
}
