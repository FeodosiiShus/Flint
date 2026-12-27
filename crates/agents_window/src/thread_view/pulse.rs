//! What moves while the agent works: breathing icons, the spinner and its clock. The timeline
//! only says where they are; the thread's view paints them over it, so a step redraws neither
//! the transcript nor the composer.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    Bounds, ContentMask, EntityId, Hsla, Pixels, TextAlign, TextRun, TransformationMatrix, canvas,
    fill, point, pulsating_between, radians,
};
use ui::{SPINNER_TRACK_OPACITY, prelude::*};
use util::ResultExt as _;

use super::format::format_duration;
use crate::text_style::AgentText;

const PULSE_PERIOD: Duration = Duration::from_millis(1200);
/// Often enough for a slow fade; every step redraws the window.
pub(crate) const PULSE_STEP: Duration = Duration::from_millis(66);
const FAINTEST: f32 = 0.35;
const SPIN_PERIOD: Duration = Duration::from_millis(960);
/// The spinner jumps from one of these positions to the next, like the clock hands of a terminal's
/// spinner.
const SPIN_STEPS: f32 = 8.;
/// A turn shorter than this is not worth counting.
const CLOCK_SHOWS_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone)]
enum PulseShape {
    Icon { path: SharedString, color: Hsla },
    Bar { color: Hsla, corner_radius: Pixels },
    Spinner { color: Hsla },
    Clock { since: Instant, color: Hsla },
}

struct PlacedShape {
    shape: PulseShape,
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
}

/// The running shapes of one timeline, as last drawn.
#[derive(Clone, Default)]
pub(crate) struct Pulses(Rc<PulsesState>);

#[derive(Default)]
struct PulsesState {
    shapes: RefCell<Vec<PlacedShape>>,
    started: Cell<Option<Instant>>,
    step_pending: Cell<bool>,
}

impl Pulses {
    /// Forgets the shapes before the view holding them draws them again.
    pub(crate) fn clear(&self) {
        self.0.shapes.borrow_mut().clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.shapes.borrow().len()
    }

    pub(crate) fn icon(&self, icon: IconName, size: IconSize, color: Color, cx: &App) -> Div {
        self.shape(PulseShape::Icon {
            path: icon.path().into(),
            color: color.color(cx),
        })
        .flex_none()
        .size(size.rems())
    }

    pub(crate) fn bar(&self, color: Hsla, corner_radius: Pixels) -> Div {
        self.shape(PulseShape::Bar {
            color,
            corner_radius,
        })
    }

    pub(crate) fn spinner(&self, size: IconSize, color: Color, cx: &App) -> Div {
        self.shape(PulseShape::Spinner {
            color: color.color(cx),
        })
        .flex_none()
        .size(size.rems())
    }

    /// How long something has been running, once that is long enough to say.
    pub(crate) fn clock(&self, since: Instant, color: Color, cx: &App) -> Div {
        self.shape(PulseShape::Clock {
            since,
            color: color.color(cx),
        })
        .h(AgentText::Caption.row_height(cx))
    }

    fn shape(&self, shape: PulseShape) -> Div {
        let state = self.0.clone();
        div().child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let mask = window.content_mask();
                    if mask.bounds.intersects(&bounds) {
                        state.shapes.borrow_mut().push(PlacedShape {
                            shape,
                            bounds,
                            mask,
                        });
                    }
                },
            )
            .size_full(),
        )
    }

    /// Paints the shapes over the view that placed them, and has `view` draw again for the next
    /// step while there are any.
    pub(crate) fn paint(&self, view: EntityId, window: &mut Window, cx: &mut App) {
        let shapes = self.0.shapes.borrow();
        if shapes.is_empty() {
            self.0.started.set(None);
            return;
        }
        let (opacity, turn) = if cx.reduce_motion() {
            (1., 0.)
        } else {
            let now = cx.background_executor().now();
            let started = self.0.started.get().unwrap_or(now);
            self.0.started.set(Some(started));
            let elapsed = now.saturating_duration_since(started).as_secs_f32();
            let breath = (elapsed / PULSE_PERIOD.as_secs_f32()).fract();
            (
                pulsating_between(FAINTEST, 1.)(breath),
                stepped_turn(elapsed / SPIN_PERIOD.as_secs_f32()),
            )
        };
        for placed in shapes.iter() {
            window.with_content_mask(Some(placed.mask), |window| match &placed.shape {
                PulseShape::Icon { path, color } => {
                    window
                        .paint_svg(
                            placed.bounds,
                            path.clone(),
                            None,
                            TransformationMatrix::default(),
                            color.opacity(opacity),
                            cx,
                        )
                        .log_err();
                }
                PulseShape::Bar {
                    color,
                    corner_radius,
                } => window.paint_quad(
                    fill(placed.bounds, color.opacity(opacity)).corner_radii(*corner_radius),
                ),
                PulseShape::Spinner { color } => {
                    let center = placed.bounds.center();
                    let scale_factor = window.scale_factor();
                    let rotation = TransformationMatrix::unit()
                        .translate(center.scale(scale_factor))
                        .rotate(radians(turn * std::f32::consts::TAU))
                        .translate(center.scale(-scale_factor));
                    window
                        .paint_svg(
                            placed.bounds,
                            IconName::SpinnerTrack.path().into(),
                            None,
                            TransformationMatrix::default(),
                            color.opacity(SPINNER_TRACK_OPACITY),
                            cx,
                        )
                        .log_err();
                    window
                        .paint_svg(
                            placed.bounds,
                            IconName::Spinner.path().into(),
                            None,
                            rotation,
                            *color,
                            cx,
                        )
                        .log_err();
                }
                PulseShape::Clock { since, color } => {
                    if let Some(text) = clock_text(since.elapsed()) {
                        paint_clock(text, placed.bounds, *color, window, cx);
                    }
                }
            });
        }
        if window.is_visible() && !cx.reduce_motion() && !self.0.step_pending.replace(true) {
            let state = self.0.clone();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(PULSE_STEP).await;
                    state.step_pending.set(false);
                    cx.update(|_, cx| cx.notify(view)).ok();
                })
                .detach();
        }
    }
}

/// The part of a whole turn a spinner has made after `turns`, in steps.
fn stepped_turn(turns: f32) -> f32 {
    (turns.fract() * SPIN_STEPS).floor() / SPIN_STEPS
}

fn clock_text(elapsed: Duration) -> Option<SharedString> {
    (elapsed >= CLOCK_SHOWS_AFTER).then(|| format_duration(elapsed).into())
}

fn paint_clock(
    text: SharedString,
    bounds: Bounds<Pixels>,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    let run = TextRun {
        len: text.len(),
        font: AgentText::Caption.font(cx),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text, AgentText::Caption.size(cx), &[run], None);
    line.paint(
        point(bounds.left(), bounds.top()),
        bounds.size.height,
        TextAlign::Left,
        None,
        window,
        cx,
    )
    .log_err();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spinner_goes_round_in_steps() {
        assert_eq!(stepped_turn(0.), 0.);
        assert_eq!(stepped_turn(0.12), 0.);
        assert_eq!(stepped_turn(0.13), 0.125);
        assert_eq!(stepped_turn(3.99), 0.875);
        assert_eq!(stepped_turn(4.), 0.);
    }

    #[test]
    fn the_clock_shows_only_for_turns_that_take_long() {
        assert_eq!(clock_text(Duration::from_secs(9)), None);
        assert_eq!(clock_text(Duration::from_secs(10)), Some("10s".into()));
        assert_eq!(clock_text(Duration::from_secs(75)), Some("1m 15s".into()));
    }
}
