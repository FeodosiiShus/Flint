use gpui::{Pixels, px};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonMetrics {
    pub width: Pixels,
    pub icon_column_width: Pixels,
    pub icon_offset_x: Pixels,
    pub action_gap: Pixels,
    pub border_stroke_width: Pixels,
    pub corner_radius: Pixels,
    pub window_inset: Pixels,
    /// The gap between the stacked balloons.
    pub stack_gap: Pixels,
    /// IntelliJ's New UI puts the 16 px close glyph 9 px from the balloon's top and right
    /// edges, so the 20 px hover circle around it starts 7 px in.
    pub close_inset: Pixels,
}

pub const BALLOON_METRICS: BalloonMetrics = BalloonMetrics {
    width: px(360.),
    icon_column_width: px(16.),
    icon_offset_x: px(0.),
    action_gap: px(16.),
    border_stroke_width: px(1.),
    corner_radius: px(12.),
    window_inset: px(8.),
    stack_gap: px(8.),
    close_inset: px(12.),
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonContentInsets {
    pub top: Pixels,
    pub left: Pixels,
    pub bottom: Pixels,
    pub right: Pixels,
    pub gap: Pixels,
}

pub const BALLOON_CONTENT_INSETS: BalloonContentInsets = BalloonContentInsets {
    top: px(11.),
    left: px(11.),
    bottom: px(11.),
    right: px(11.),
    gap: px(8.),
};

pub const BALLOON_MAX_VISIBLE_ACTIONS: usize = 2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_balloon_uses_intellij_width() {
        assert_eq!(BALLOON_METRICS.width, px(360.));
    }

    #[test]
    fn the_icon_column_the_action_gap_and_the_margins_match_the_intellij_balloon() {
        assert_eq!(BALLOON_METRICS.icon_column_width, px(16.));
        assert_eq!(BALLOON_METRICS.icon_offset_x, px(0.));
        assert_eq!(BALLOON_METRICS.action_gap, px(16.));
        assert_eq!(BALLOON_METRICS.window_inset, px(8.));
        assert_eq!(BALLOON_METRICS.close_inset, px(12.));
    }

    #[test]
    fn the_balloon_surface_is_a_single_pixel_border_with_a_twelve_pixel_arc() {
        assert_eq!(BALLOON_METRICS.border_stroke_width, px(1.));
        assert_eq!(BALLOON_METRICS.corner_radius, px(12.));
    }

    #[test]
    fn the_content_insets_are_the_intellij_notification_border_insets() {
        assert_eq!(BALLOON_CONTENT_INSETS.top, px(11.));
        assert_eq!(BALLOON_CONTENT_INSETS.left, px(11.));
        assert_eq!(BALLOON_CONTENT_INSETS.bottom, px(11.));
        assert_eq!(BALLOON_CONTENT_INSETS.right, px(11.));
        assert_eq!(BALLOON_CONTENT_INSETS.gap, px(8.));
    }

    #[test]
    fn two_actions_are_preferable_and_the_rest_go_into_the_more_menu() {
        assert_eq!(BALLOON_MAX_VISIBLE_ACTIONS, 2);
    }
}
