use std::time::Duration;

use gpui::{App, BoxShadow, Hsla, Pixels, hsla, px};
use theme::ActiveTheme as _;

/// The corner radii of Liquid Glass, from the smallest control to a window's islands. A control
/// nested inside a rounded surface takes [`concentric_radius`](crate::concentric_radius) of the
/// surface's radius instead, so the two corners share a centre.
pub const GLASS_RADIUS_XSMALL: Pixels = px(4.);
pub const GLASS_RADIUS_SMALL: Pixels = px(6.);
pub const GLASS_RADIUS_MEDIUM: Pixels = px(8.);
pub const GLASS_RADIUS_LARGE: Pixels = px(12.);
pub const GLASS_RADIUS_XLARGE: Pixels = px(16.);

/// The gap between a floating island — a sidebar, an inspector — and the window edges around it.
pub const GLASS_ISLAND_INSET: Pixels = px(8.);
pub const GLASS_ISLAND_RADIUS: Pixels = GLASS_RADIUS_XLARGE;

/// How far the glass of bars, sidebars and islands blurs what lies behind it.
pub const GLASS_BLUR_RADIUS: Pixels = px(20.);
/// The composer floats over a timeline of text, so it blurs a little further to keep the lines
/// scrolling under it from reading through.
pub const GLASS_COMPOSER_BLUR_RADIUS: Pixels = px(24.);

/// The specular rim along the top edge of the glass Flint draws itself.
pub const GLASS_HIGHLIGHT_OPACITY: f32 = 0.08;

/// The fills of a control on glass at rest, hovered and pressed.
const DARK_CONTROL_FILLS: [f32; 3] = [0.06, 0.1, 0.14];
const LIGHT_CONTROL_FILLS: [f32; 3] = [0.5, 0.75, 0.9];
// Over a light bar a white fill is what lifts the capsule off the glass, so light themes fill
// with white and draw the hairline in black.
const DARK_HAIRLINE_OPACITY: f32 = 0.12;
const LIGHT_HAIRLINE_OPACITY: f32 = 0.1;
const CONTROL_HAIRLINE_WIDTH: Pixels = px(1.);

/// The size and line height of the text people read and write in the agents window: the
/// composers and the timeline.
pub const GLASS_TEXT_SIZE: Pixels = px(15.);
pub const GLASS_LINE_HEIGHT: f32 = 1.5;

/// The two durations of glass motion: a control's state changing, and a surface or row coming
/// in. Both decelerate with `ease_out_quint`.
pub const GLASS_MOTION_SHORT: Duration = Duration::from_millis(120);
pub const GLASS_MOTION_LONG: Duration = Duration::from_millis(220);

/// A capsule's corner radius: half its height, so its ends are round.
pub fn capsule_radius(height: Pixels) -> Pixels {
    height / 2.
}

/// How long a glass motion of `duration` runs: Reduce Motion asks for state changes to happen at
/// once.
pub fn glass_motion_duration(duration: Duration, reduce_motion: bool) -> Duration {
    if reduce_motion {
        Duration::ZERO
    } else {
        duration
    }
}

/// How far the composer's glass blurs, kept the same distance above the `glass.blur_radius`
/// setting as [`GLASS_COMPOSER_BLUR_RADIUS`] is above [`GLASS_BLUR_RADIUS`].
pub fn composer_blur_radius(blur_radius: Pixels) -> Pixels {
    blur_radius + (GLASS_COMPOSER_BLUR_RADIUS - GLASS_BLUR_RADIUS)
}

/// The specular rim of glass, drawn as a 1 px inset shadow along the top edge.
pub fn glass_highlight() -> Hsla {
    hsla(0., 0., 1., GLASS_HIGHLIGHT_OPACITY)
}

/// The shadow of glass that floats over content, like the composer: a wide soft drop and a tight
/// contact shadow.
pub fn glass_floating_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.), px(8.), hsla(0., 0., 0., 0.18))
            .blur_radius(px(24.))
            .spread_radius(px(-4.)),
        BoxShadow::new(px(0.), px(2.), hsla(0., 0., 0., 0.12))
            .blur_radius(px(6.))
            .spread_radius(px(-2.)),
    ]
}

/// The Liquid Glass capsule the title bar widgets and the search field sit in, and the fills of
/// every other control on glass: a translucent fill over the glass bar with a hairline edge. With
/// Reduce Transparency the bar is opaque, so the capsule takes the theme's opaque element colours
/// instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolbarWidgetColors {
    pub rest: Hsla,
    pub hover: Hsla,
    pub open: Hsla,
    pub hairline: Hsla,
    pub border: Hsla,
    pub rim: Option<Hsla>,
}

impl ToolbarWidgetColors {
    pub fn current(cx: &App) -> Self {
        let colors = cx.theme().colors();
        Self {
            rest: colors.element_background,
            hover: colors.element_hover,
            open: colors.element_active,
            hairline: colors.border_variant,
            border: colors.border_variant,
            rim: None,
        }
    }

    /// The colours over glass, for a light or a dark theme.
    pub fn glass(is_light: bool) -> Self {
        let [rest, hover, open] = if is_light {
            LIGHT_CONTROL_FILLS
        } else {
            DARK_CONTROL_FILLS
        };
        let hairline = if is_light {
            hsla(0., 0., 0., LIGHT_HAIRLINE_OPACITY)
        } else {
            hsla(0., 0., 1., DARK_HAIRLINE_OPACITY)
        };
        Self {
            rest: hsla(0., 0., 1., rest),
            hover: hsla(0., 0., 1., hover),
            open: hsla(0., 0., 1., open),
            hairline,
            border: hairline,
            rim: Some(glass_highlight()),
        }
    }

    /// The hairline edge and the specular rim along the top of the glass. Both are inset
    /// shadows, so they take no room from the padding and leave the border free for the focus
    /// ring.
    pub fn capsule_shadows(&self) -> Vec<BoxShadow> {
        let hairline = BoxShadow::new(px(0.), px(0.), self.hairline)
            .spread_radius(CONTROL_HAIRLINE_WIDTH)
            .inset();
        let mut shadows = vec![hairline];
        if let Some(rim) = self.rim {
            shadows.push(BoxShadow::new(px(0.), px(1.), rim).inset());
        }
        shadows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concentric_radius;
    use gpui::point;

    #[test]
    fn radii_step_from_controls_to_islands() {
        assert_eq!(
            [
                GLASS_RADIUS_XSMALL,
                GLASS_RADIUS_SMALL,
                GLASS_RADIUS_MEDIUM,
                GLASS_RADIUS_LARGE,
                GLASS_RADIUS_XLARGE,
            ],
            [px(4.), px(6.), px(8.), px(12.), px(16.)]
        );
        assert_eq!(GLASS_ISLAND_RADIUS, px(16.));
        assert_eq!(GLASS_ISLAND_INSET, px(8.));
    }

    #[test]
    fn a_row_inset_in_an_island_keeps_its_corners_concentric() {
        assert_eq!(
            concentric_radius(GLASS_ISLAND_RADIUS, GLASS_ISLAND_INSET),
            GLASS_RADIUS_MEDIUM,
            "a sidebar row 8 px inside a 16 px island has the 8 px row radius"
        );
        assert_eq!(concentric_radius(GLASS_RADIUS_SMALL, px(10.)), px(0.));
    }

    #[test]
    fn capsules_are_round_at_any_height() {
        assert_eq!(capsule_radius(px(26.)), px(13.));
        assert_eq!(capsule_radius(px(32.)), px(16.));
        assert_eq!(capsule_radius(px(0.)), px(0.));
    }

    #[test]
    fn controls_on_dark_glass_lift_with_white() {
        let colors = ToolbarWidgetColors::glass(false);
        let white = |alpha| hsla(0., 0., 1., alpha);
        assert_eq!(
            [colors.rest, colors.hover, colors.open],
            [white(0.06), white(0.1), white(0.14)]
        );
        assert_eq!(colors.hairline, white(0.12));
        assert_eq!(colors.rim, Some(white(0.08)));
    }

    #[test]
    fn controls_on_light_glass_fill_with_white_and_edge_with_black() {
        let colors = ToolbarWidgetColors::glass(true);
        let white = |alpha| hsla(0., 0., 1., alpha);
        assert_eq!(
            [colors.rest, colors.hover, colors.open],
            [white(0.5), white(0.75), white(0.9)]
        );
        assert_eq!(colors.hairline, hsla(0., 0., 0., 0.1));
    }

    #[test]
    fn each_control_state_is_stronger_than_the_last() {
        for is_light in [false, true] {
            let colors = ToolbarWidgetColors::glass(is_light);
            assert!(colors.rest.a < colors.hover.a && colors.hover.a < colors.open.a);
        }
    }

    #[test]
    fn the_capsule_edge_and_rim_take_no_room() {
        let shadows = ToolbarWidgetColors::glass(false).capsule_shadows();
        assert_eq!(shadows.len(), 2);
        assert!(shadows.iter().all(|shadow| shadow.inset));
        assert_eq!(shadows[1].offset, point(px(0.), px(1.)));
    }

    #[test]
    fn floating_glass_casts_a_wide_and_a_contact_shadow() {
        let shadows = glass_floating_shadow();
        let described = shadows
            .iter()
            .map(|shadow| {
                (
                    shadow.offset.y,
                    shadow.blur_radius,
                    shadow.spread_radius,
                    shadow.color.a,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            described,
            [
                (px(8.), px(24.), px(-4.), 0.18),
                (px(2.), px(6.), px(-2.), 0.12)
            ]
        );
        assert!(shadows.iter().all(|shadow| !shadow.inset));
    }

    #[test]
    fn the_composer_blurs_further_than_the_bars() {
        assert_eq!(GLASS_BLUR_RADIUS, px(20.));
        assert_eq!(composer_blur_radius(GLASS_BLUR_RADIUS), px(24.));
        assert_eq!(
            composer_blur_radius(px(8.)),
            px(12.),
            "the composer follows a blur the user set"
        );
        assert_eq!(
            theme_settings::DEFAULT_GLASS_BLUR_RADIUS,
            GLASS_BLUR_RADIUS,
            "the glass setting starts at the token"
        );
    }

    #[test]
    fn text_reads_at_fifteen_with_room_between_lines() {
        assert_eq!(GLASS_TEXT_SIZE, px(15.));
        assert_eq!(GLASS_TEXT_SIZE * GLASS_LINE_HEIGHT, px(22.5));
    }

    #[test]
    fn reduce_motion_makes_glass_motion_instant() {
        assert_eq!(GLASS_MOTION_SHORT, Duration::from_millis(120));
        assert_eq!(GLASS_MOTION_LONG, Duration::from_millis(220));
        assert_eq!(
            glass_motion_duration(GLASS_MOTION_LONG, false),
            GLASS_MOTION_LONG
        );
        assert_eq!(
            glass_motion_duration(GLASS_MOTION_LONG, true),
            Duration::ZERO
        );
    }
}

#[cfg(test)]
#[path = "glass_tokens_deep_tests.rs"]
mod glass_tokens_deep_tests;
