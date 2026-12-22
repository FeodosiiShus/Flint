//! The breathing of what is still running. The timeline only says where its running icons are;
//! the thread's view paints them over it, so a breath redraws neither the transcript nor the
//! composer.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    Bounds, ContentMask, EntityId, Hsla, Pixels, TransformationMatrix, canvas, fill,
    pulsating_between,
};
use ui::prelude::*;
use util::ResultExt as _;

const PULSE_PERIOD: Duration = Duration::from_millis(1200);
/// Often enough for a slow fade; every step redraws the window.
pub(crate) const PULSE_STEP: Duration = Duration::from_millis(66);
const FAINTEST: f32 = 0.35;

#[derive(Clone)]
enum PulseShape {
    Icon { path: SharedString, color: Hsla },
    Bar { color: Hsla, corner_radius: Pixels },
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
        let opacity = if cx.reduce_motion() {
            1.
        } else {
            let now = cx.background_executor().now();
            let started = self.0.started.get().unwrap_or(now);
            self.0.started.set(Some(started));
            let elapsed = now.saturating_duration_since(started).as_secs_f32();
            pulsating_between(FAINTEST, 1.)((elapsed / PULSE_PERIOD.as_secs_f32()).fract())
        };
        for placed in shapes.iter() {
            window.with_content_mask(Some(placed.mask.clone()), |window| match &placed.shape {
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
            });
        }
        if !cx.reduce_motion() && !self.0.step_pending.replace(true) {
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
