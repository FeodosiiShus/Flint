use serde::Deserialize;
use ui::Pixels;

#[derive(Debug)]
pub enum ScrollDirection {
    Upwards,
    Downwards,
    Rightwards,
    Leftwards,
}

impl ScrollDirection {
    pub fn is_upwards(&self) -> bool {
        matches!(self, ScrollDirection::Upwards)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub enum ScrollAmount {
    // Scroll N lines (positive is towards the end of the document)
    Line(f32),
    // Scroll N pages (positive is towards the end of the document)
    Page(f32),
    // Scroll N columns (positive is towards the right of the document)
    Column(f32),
    // Scroll N page width (positive is towards the right of the document)
    PageWidth(f32),
}

impl ScrollAmount {
    pub fn lines(&self, mut visible_line_count: f64) -> f64 {
        match self {
            Self::Line(count) => *count as f64,
            Self::Page(count) => {
                // for full pages subtract one to leave an anchor line
                if self.is_full_page() {
                    visible_line_count -= 1.0
                }
                (visible_line_count * (*count as f64)).trunc()
            }
            Self::Column(_count) => 0.0,
            Self::PageWidth(_count) => 0.0,
        }
    }

    pub fn columns(&self, visible_column_count: f64) -> f64 {
        match self {
            Self::Line(_count) => 0.0,
            Self::Page(_count) => 0.0,
            Self::Column(count) => *count as f64,
            Self::PageWidth(count) => (visible_column_count * *count as f64).trunc(),
        }
    }

    pub fn pixels(&self, line_height: Pixels, height: Pixels) -> Pixels {
        match self {
            ScrollAmount::Line(x) => line_height * *x,
            ScrollAmount::Page(x) => height * *x,
            // This function seems to only be leveraged by the popover that is
            // displayed by the editor when, for example, viewing a function's
            // documentation. Right now that only supports vertical scrolling,
            // so I'm leaving this at 0.0 for now to try and make it clear that
            // this should not have an impact on that?
            ScrollAmount::Column(_) => Pixels::ZERO,
            ScrollAmount::PageWidth(_) => Pixels::ZERO,
        }
    }

    pub fn is_full_page(&self) -> bool {
        matches!(self, ScrollAmount::Page(count) if count.abs() == 1.0)
    }

    pub fn direction(&self) -> ScrollDirection {
        match self {
            Self::Line(amount) if amount.is_sign_positive() => ScrollDirection::Downwards,
            Self::Page(amount) if amount.is_sign_positive() => ScrollDirection::Downwards,
            Self::Column(amount) if amount.is_sign_positive() => ScrollDirection::Rightwards,
            Self::Column(amount) if amount.is_sign_negative() => ScrollDirection::Leftwards,
            _ => ScrollDirection::Upwards,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn an_amount_scrolls_only_along_its_own_axis() {
        let cases = [
            (ScrollAmount::Line(-2.5), -2.5, 0.0),
            (ScrollAmount::Page(1.0), 10.0, 0.0),
            (ScrollAmount::Page(-1.0), -10.0, 0.0),
            (ScrollAmount::Page(2.0), 22.0, 0.0),
            (ScrollAmount::Page(0.5), 5.0, 0.0),
            (ScrollAmount::Column(-3.0), 0.0, -3.0),
            (ScrollAmount::PageWidth(-0.5), 0.0, -10.0),
            (ScrollAmount::PageWidth(1.0), 0.0, 21.0),
        ];

        for (amount, lines, columns) in cases {
            assert_eq!(amount.lines(11.0), lines, "{amount:?} lines");
            assert_eq!(amount.columns(21.5), columns, "{amount:?} columns");
        }
    }

    #[test]
    fn only_vertical_amounts_move_a_popover() {
        let cases = [
            (ScrollAmount::Line(-2.0), px(-40.)),
            (ScrollAmount::Page(0.5), px(250.)),
            (ScrollAmount::Column(10.0), px(0.)),
            (ScrollAmount::PageWidth(10.0), px(0.)),
        ];

        for (amount, pixels) in cases {
            assert_eq!(amount.pixels(px(20.), px(500.)), pixels, "{amount:?}");
        }
    }

    #[test]
    fn the_sign_of_an_amount_gives_its_direction() {
        let cases = [
            (ScrollAmount::Line(1.0), ScrollDirection::Downwards),
            (ScrollAmount::Line(-1.0), ScrollDirection::Upwards),
            (ScrollAmount::Page(1.0), ScrollDirection::Downwards),
            (ScrollAmount::Page(-1.0), ScrollDirection::Upwards),
            (ScrollAmount::Column(1.0), ScrollDirection::Rightwards),
            (ScrollAmount::Column(-1.0), ScrollDirection::Leftwards),
        ];

        for (amount, direction) in cases {
            assert_eq!(
                std::mem::discriminant(&amount.direction()),
                std::mem::discriminant(&direction),
                "{amount:?}"
            );
            assert_eq!(
                amount.direction().is_upwards(),
                matches!(direction, ScrollDirection::Upwards),
                "{amount:?}"
            );
        }
    }
}
