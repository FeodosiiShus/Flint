use std::time::Duration;

use gpui::{Bounds, Hsla, Orbit, Point, RenderOnce, Window, canvas, fill, point, size};

use crate::Indicator;
use crate::prelude::*;

const SNAKE_DOT_COUNT: usize = 5;
const SNAKE_PERIOD: Duration = Duration::from_millis(900);
const SNAKE_DOT_PHASE_STEP: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityIndicatorKind {
    Running,
    Completed,
    NeedsAttention,
    Failed,
    Closed,
}

#[derive(IntoElement)]
pub struct ActivityIndicator {
    kind: ActivityIndicatorKind,
    size: IconSize,
}

impl ActivityIndicator {
    pub fn new(kind: ActivityIndicatorKind) -> Self {
        Self {
            kind,
            size: IconSize::XSmall,
        }
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for ActivityIndicator {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.kind {
            ActivityIndicatorKind::Running => {
                let side = self.size.rems().to_pixels(window.rem_size()).round();
                let color = Color::Muted.color(cx);

                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        paint_snake(bounds.origin, side.as_f32(), color, window, cx)
                    },
                )
                .flex_none()
                .size(side)
                .into_any_element()
            }
            ActivityIndicatorKind::Completed => Icon::new(IconName::Check)
                .size(self.size)
                .color(Color::Success)
                .into_any_element(),
            ActivityIndicatorKind::NeedsAttention => Icon::new(IconName::Warning)
                .size(self.size)
                .color(crate::waiting_color(cx))
                .into_any_element(),
            ActivityIndicatorKind::Failed => Icon::new(IconName::XCircle)
                .size(self.size)
                .color(Color::Error)
                .into_any_element(),
            ActivityIndicatorKind::Closed => {
                Indicator::dot().color(Color::Disabled).into_any_element()
            }
        }
    }
}

fn paint_snake(origin: Point<Pixels>, side: f32, color: Hsla, window: &mut Window, cx: &mut App) {
    let min_diameter = side * 0.14;
    let max_diameter = side * 0.26;
    let amplitude_x = side * 0.04;
    let amplitude_y = side * 0.16;
    let left_margin = max_diameter / 2.0 + amplitude_x;
    let right_margin = side - max_diameter / 2.0 - amplitude_x;
    let spacing = (right_margin - left_margin) / (SNAKE_DOT_COUNT - 1) as f32;

    for index in 0..SNAKE_DOT_COUNT {
        let progress = index as f32 / (SNAKE_DOT_COUNT - 1) as f32;
        let diameter = min_diameter + (max_diameter - min_diameter) * progress;
        let center_x = left_margin + spacing * index as f32;
        let phase = index as f32 * SNAKE_DOT_PHASE_STEP;
        let rest = origin + point(px(center_x - diameter / 2.0), px((side - diameter) / 2.0));
        let dot_at = |top_left: Point<Pixels>| {
            fill(
                Bounds::new(top_left, size(px(diameter), px(diameter))),
                color,
            )
            .corner_radii(px(diameter / 2.0))
        };

        if cx.reduce_motion() {
            let start = point(px(phase.cos() * amplitude_x), px(phase.sin() * amplitude_y));
            window.paint_quad(dot_at(rest + start));
        } else {
            window.paint_orbiting_quad(
                dot_at(rest),
                Orbit {
                    radius: point(px(amplitude_x), px(amplitude_y)),
                    period: SNAKE_PERIOD,
                    phase,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Quad, Render, TestAppContext, VisualTestContext};

    const INDICATOR_SELECTOR: &str = "RUNNING_ACTIVITY_INDICATOR";

    struct RunningIndicatorProbe;

    impl Render for RunningIndicatorProbe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().p_4().flex().items_start().child(
                div()
                    .debug_selector(|| INDICATOR_SELECTOR.into())
                    .flex_none()
                    .child(ActivityIndicator::new(ActivityIndicatorKind::Running)),
            )
        }
    }

    fn init_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let settings_store = settings::SettingsStore::test(cx);
            cx.set_global(settings_store);
            theme_settings::init(theme::LoadThemes::JustBase, cx);
        });
    }

    fn quads_inside_indicator(cx: &mut VisualTestContext) -> Vec<Quad> {
        let bounds = cx
            .debug_bounds(INDICATOR_SELECTOR)
            .expect("the running indicator is drawn");
        let (scale_factor, quads) =
            cx.update(|window, _| (window.scale_factor(), window.painted_quads()));
        let bounds = bounds.scale(scale_factor);
        quads
            .into_iter()
            .filter(|quad| bounds.contains(&quad.bounds.center()))
            .collect()
    }

    fn is_round(quad: &Quad) -> bool {
        let radius = quad.corner_radii.top_left.0;
        radius > 0. && (radius * 2. - quad.bounds.size.width.0).abs() <= 1.
    }

    #[gpui::test]
    fn running_indicator_paints_five_round_dots(cx: &mut TestAppContext) {
        init_theme(cx);
        let (_, cx) = cx.add_window_view(|_, _| RunningIndicatorProbe);

        let quads = quads_inside_indicator(cx);

        assert_eq!(quads.len(), SNAKE_DOT_COUNT);
        assert!(quads.iter().all(is_round));
    }

    #[gpui::test]
    fn running_indicator_stands_still_with_reduced_motion(cx: &mut TestAppContext) {
        init_theme(cx);
        cx.update(|cx| cx.set_reduce_motion(true));
        let (_, cx) = cx.add_window_view(|_, _| RunningIndicatorProbe);

        assert_eq!(quads_inside_indicator(cx).len(), SNAKE_DOT_COUNT);
        assert_eq!(
            cx.update(|window, cx| window.simulate_next_frame(cx)),
            0,
            "nothing is scheduled for the next frame"
        );
    }
}
