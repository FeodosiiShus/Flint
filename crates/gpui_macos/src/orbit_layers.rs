use std::{f64::consts::TAU, time::Duration};

use gpui::{CompositedOrbit, Orbit, Pixels, Point, point};
use objc2::{
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_core_graphics::CGColor;
use objc2_foundation::{NSArray, NSDictionary, NSNull, NSPoint, NSRect, NSSize, NSString, NSValue};
use objc2_quartz_core::{
    CAAction, CAAutoresizingMask, CACurrentMediaTime, CAFrameRateRange, CAKeyframeAnimation,
    CALayer, CAMediaTiming, CATransaction,
};

const ORBIT_SEGMENTS: usize = 32;
const ORBIT_ANIMATION_KEY: &str = "orbit";
const FRAME_RATE_RANGE: CAFrameRateRange = CAFrameRateRange {
    minimum: 30.,
    maximum: 60.,
    preferred: 60.,
};

#[derive(Default)]
pub(crate) struct OrbitLayers {
    container: Option<Retained<CALayer>>,
    dots: Vec<Dot>,
    shown: usize,
}

impl OrbitLayers {
    pub(crate) fn set_orbits(
        &mut self,
        parent: &CALayer,
        orbits: &[CompositedOrbit],
        time: Duration,
        scale_factor: f32,
    ) {
        if orbits.is_empty() {
            self.clear();
            return;
        }

        without_implicit_actions(|| {
            let container = self.container.get_or_insert_with(new_container);
            if container.superlayer().is_none() {
                container.setFrame(parent.bounds());
                parent.addSublayer(container);
            }

            for dot in self.dots.iter_mut().take(self.shown).skip(orbits.len()) {
                dot.hide();
            }
            if self.dots.len() < orbits.len() {
                self.dots.resize_with(orbits.len(), Dot::new);
            }
            for (index, (dot, orbit)) in self.dots.iter_mut().zip(orbits).enumerate() {
                if index >= self.shown {
                    container.addSublayer(&dot.layer);
                }
                dot.show(orbit, time, scale_factor);
            }
            self.shown = orbits.len();
        });
    }

    pub(crate) fn set_contents_scale(&self, scale_factor: f32) {
        if self.dots.is_empty() {
            return;
        }

        without_implicit_actions(|| {
            for dot in &self.dots {
                dot.layer.setContentsScale(f64::from(scale_factor));
            }
        });
    }

    pub(crate) fn clear(&mut self) {
        if self.shown == 0 {
            return;
        }

        without_implicit_actions(|| {
            for dot in self.dots.iter_mut().take(self.shown) {
                dot.hide();
            }
            if let Some(container) = &self.container {
                container.removeFromSuperlayer();
            }
        });
        self.shown = 0;
    }
}

struct Dot {
    layer: Retained<CALayer>,
    animated_orbit: Option<Orbit>,
}

impl Dot {
    fn new() -> Self {
        Self {
            layer: CALayer::new(),
            animated_orbit: None,
        }
    }

    fn show(&mut self, composited: &CompositedOrbit, time: Duration, scale_factor: f32) {
        let CompositedOrbit {
            bounds,
            corner_radius,
            color,
            orbit,
        } = composited;
        let width = f64::from(bounds.size.width.as_f32());
        let height = f64::from(bounds.size.height.as_f32());
        let mut center = NSPoint::new(
            f64::from(bounds.origin.x.as_f32()) + width / 2.,
            f64::from(bounds.origin.y.as_f32()) + height / 2.,
        );
        let moves = !orbit.period.is_zero() && orbit.radius != Point::default();
        if !moves {
            let displacement = orbit_offset(orbit.radius, f64::from(orbit.phase));
            center.x += displacement.x;
            center.y += displacement.y;
        }

        self.layer.setBounds(NSRect::new(
            NSPoint::new(0., 0.),
            NSSize::new(width, height),
        ));
        self.layer.setPosition(center);
        self.layer
            .setCornerRadius(f64::from(corner_radius.as_f32()).min(width.min(height) / 2.));
        let color = color.to_rgb();
        self.layer.setBackgroundColor(Some(&CGColor::new_srgb(
            f64::from(color.r),
            f64::from(color.g),
            f64::from(color.b),
            f64::from(color.a),
        )));
        self.layer.setContentsScale(f64::from(scale_factor));

        let animated_orbit = moves.then_some(*orbit);
        if self.animated_orbit != animated_orbit {
            self.layer.removeAllAnimations();
            if let Some(orbit) = animated_orbit {
                self.layer.addAnimation_forKey(
                    &orbit_animation(orbit, time),
                    Some(&NSString::from_str(ORBIT_ANIMATION_KEY)),
                );
            }
            self.animated_orbit = animated_orbit;
        }
    }

    fn hide(&mut self) {
        self.layer.removeAllAnimations();
        self.layer.removeFromSuperlayer();
        self.animated_orbit = None;
    }
}

fn without_implicit_actions(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}

fn new_container() -> Retained<CALayer> {
    let container = CALayer::new();
    container.setGeometryFlipped(true);
    container.setAutoresizingMask(
        CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable,
    );

    let null = NSNull::null();
    let no_action = ProtocolObject::<dyn CAAction>::from_ref(&*null);
    let bounds = NSString::from_str("bounds");
    let position = NSString::from_str("position");
    container.setActions(Some(&NSDictionary::from_slices(
        &[&*bounds, &*position],
        &[no_action, no_action],
    )));
    container
}

fn orbit_animation(orbit: Orbit, time: Duration) -> Retained<CAKeyframeAnimation> {
    let animation =
        CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str("position")));
    let values = orbit_key_points(orbit.radius).map(|offset| {
        // SAFETY: the point is passed by value and boxed, so nothing is borrowed.
        let value = unsafe { NSValue::valueWithPoint(NSPoint::new(offset.x, offset.y)) };
        Retained::into_super(Retained::into_super(value))
    });
    // SAFETY: the animated `position` property takes `NSValue`-boxed points.
    unsafe { animation.setValues(Some(&NSArray::from_retained_slice(&values))) };
    animation.setAdditive(true);
    animation.setDuration(orbit.period.as_secs_f64());
    animation.setRepeatCount(f32::INFINITY);
    animation.setRemovedOnCompletion(false);
    animation.setBeginTime(CACurrentMediaTime());
    animation.setTimeOffset(phase_offset(time, orbit.period, orbit.phase));
    if animation.respondsToSelector(sel!(setPreferredFrameRateRange:)) {
        animation.setPreferredFrameRateRange(FRAME_RATE_RANGE);
    }
    animation
}

fn orbit_offset(radius: Point<Pixels>, angle: f64) -> Point<f64> {
    point(
        f64::from(radius.x.as_f32()) * angle.cos(),
        f64::from(radius.y.as_f32()) * angle.sin(),
    )
}

fn orbit_key_points(radius: Point<Pixels>) -> [Point<f64>; ORBIT_SEGMENTS + 1] {
    std::array::from_fn(|index| {
        let turn = (index % ORBIT_SEGMENTS) as f64 / ORBIT_SEGMENTS as f64;
        orbit_offset(radius, TAU * turn)
    })
}

fn phase_offset(time: Duration, period: Duration, phase: f32) -> f64 {
    if period.is_zero() {
        return 0.;
    }

    let elapsed_turns = (time.as_nanos() % period.as_nanos()) as f64 / period.as_nanos() as f64;
    let turns = (elapsed_turns + f64::from(phase) / TAU).rem_euclid(1.);
    if turns < 1. {
        turns * period.as_secs_f64()
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use gpui::px;

    use super::*;

    const PERIOD: Duration = Duration::from_millis(900);

    fn assert_near(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not within {tolerance} of {expected}"
        );
    }

    fn assert_point(actual: Point<f64>, x: f64, y: f64) {
        assert_near(actual.x, x, 1e-9);
        assert_near(actual.y, y, 1e-9);
    }

    #[test]
    fn key_points_close_an_ellipse_that_turns_downwards_first() {
        let points = orbit_key_points(point(px(2.), px(3.)));

        assert_eq!(points.len(), 33);
        assert_eq!(points.first(), points.last());
        assert_point(points[0], 2., 0.);
        assert_point(points[8], 0., 3.);
        assert_point(points[16], -2., 0.);
        assert_point(points[24], 0., -3.);
        assert!(points[1].y > 0.);
    }

    #[test]
    fn animation_follows_the_orbit_formula_for_any_time_and_phase() {
        let radius = point(px(2.), px(3.));
        let points = orbit_key_points(radius);

        for milliseconds in [0, 100, 225, 450, 899, 900, 12_345] {
            for phase in [0., 0.4, FRAC_PI_2, PI, -1.3, 8.] {
                let time = Duration::from_millis(milliseconds);
                let segment = phase_offset(time, PERIOD, phase) / PERIOD.as_secs_f64()
                    * ORBIT_SEGMENTS as f64;
                let index = segment as usize;
                let fraction = segment.fract();
                let (from, to) = (points[index], points[index + 1]);

                let angle = TAU * (milliseconds % 900) as f64 / 900. + f64::from(phase);
                assert_near(from.x + (to.x - from.x) * fraction, 2. * angle.cos(), 0.015);
                assert_near(from.y + (to.y - from.y) * fraction, 3. * angle.sin(), 0.015);
            }
        }
    }

    #[test]
    fn phase_offset_stays_within_one_period() {
        for milliseconds in [0, 1, 450, 899, 900, 901, 86_400_000] {
            for phase in [0., -1e-9, 1e-9, -PI, PI, -100., 100.] {
                let offset = phase_offset(Duration::from_millis(milliseconds), PERIOD, phase);

                assert!(
                    (0. ..PERIOD.as_secs_f64()).contains(&offset),
                    "offset {offset} at {milliseconds} ms with phase {phase}"
                );
            }
        }
    }

    #[test]
    fn phase_offset_wraps_with_the_period_and_shifts_with_the_phase() {
        let time = Duration::from_millis(225);

        assert_near(phase_offset(time, PERIOD, 0.), 0.225, 1e-6);
        assert_near(phase_offset(time + PERIOD * 3, PERIOD, 0.), 0.225, 1e-6);
        assert_near(phase_offset(time, PERIOD, FRAC_PI_2), 0.45, 1e-6);
        assert_near(phase_offset(time, PERIOD, -PI), 0.675, 1e-6);
        assert_near(
            phase_offset(Duration::ZERO, PERIOD, -FRAC_PI_2),
            0.675,
            1e-6,
        );
    }

    #[test]
    fn phase_offset_of_a_zero_period_is_zero() {
        assert_eq!(phase_offset(Duration::from_secs(5), Duration::ZERO, PI), 0.);
    }
}
