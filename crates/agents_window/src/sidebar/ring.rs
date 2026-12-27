use std::time::Duration;

use gpui::{BorderStyle, Bounds, Orbit, canvas, fill, point, quad, size};
use ui::prelude::*;

const RING_PERIOD: Duration = Duration::from_millis(900);
const RING_ARC_DOTS: usize = 10;
const RING_ARC_STEP: f32 = 0.18;

pub(super) fn turning_ring_place() -> impl IntoElement {
    h_flex()
        .flex_none()
        .size(px(16.))
        .justify_center()
        .child(turning_ring())
}

pub(super) fn turning_ring() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, cx| {
            let side = bounds.size.width;
            let stroke = px(1.5);
            let color = Color::Muted.color(cx);
            window.paint_quad(quad(
                bounds,
                side / 2.,
                gpui::transparent_black(),
                stroke,
                color.opacity(0.25),
                BorderStyle::Solid,
            ));
            let radius = (side - stroke) / 2.;
            let dot = Bounds::new(
                bounds.center() - point(stroke / 2., stroke / 2.),
                size(stroke, stroke),
            );
            for index in 0..RING_ARC_DOTS {
                let phase = index as f32 * RING_ARC_STEP;
                if cx.reduce_motion() {
                    let offset = point(radius * phase.cos(), radius * phase.sin());
                    window.paint_quad(
                        fill(Bounds::new(dot.origin + offset, dot.size), color)
                            .corner_radii(stroke / 2.),
                    );
                } else {
                    window.paint_orbiting_quad(
                        fill(dot, color).corner_radii(stroke / 2.),
                        Orbit {
                            radius: point(radius, radius),
                            period: RING_PERIOD,
                            phase,
                        },
                    );
                }
            }
        },
    )
    .flex_none()
    .size(IconSize::Small.rems())
}
