use gpui::{Pixels, px};
use ui::PlatformStyle;

use crate::TITLE_ROW_SIDE_PADDING;

/// The other windows have an icon button after the buttons of the window, whose picture starts
/// this far behind them. The title of this window has no such padding of its own.
const WINDOW_BUTTONS_GAP: Pixels = px(13.);

/// The room before the title of the settings window.
pub(crate) fn title_inset(platform: PlatformStyle, window_buttons_hidden: bool) -> Pixels {
    if platform == PlatformStyle::Mac && !window_buttons_hidden {
        px(ui::utils::TRAFFIC_LIGHT_PADDING) + WINDOW_BUTTONS_GAP
    } else {
        TITLE_ROW_SIDE_PADDING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_stands_clear_of_the_window_buttons_of_a_mac() {
        let side = TITLE_ROW_SIDE_PADDING;
        let after_buttons = px(ui::utils::TRAFFIC_LIGHT_PADDING) + px(13.);
        assert_eq!(title_inset(PlatformStyle::Mac, false), after_buttons);
        assert_eq!(title_inset(PlatformStyle::Mac, true), side);
        assert_eq!(title_inset(PlatformStyle::Linux, false), side);
        assert_eq!(title_inset(PlatformStyle::Windows, false), side);
    }
}
