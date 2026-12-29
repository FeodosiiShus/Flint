use gpui::{Bounds, Pixels, Point, Size, point, px, size};

const ZOOM_STEP: f32 = 1.25;
const MAX_SCALE: f32 = 16.;
const WHEEL_ZOOM_SENSITIVITY: f32 = 300.;
const MIN_ZOOM_FACTOR: f32 = 0.1;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct ImageZoom {
    scale: Option<f32>,
    pan: Point<Pixels>,
}

impl ImageZoom {
    pub(super) fn reset(&mut self) {
        self.scale = None;
        self.pan = Point::default();
    }

    pub(super) fn fit_scale(viewport: Bounds<Pixels>, natural: Size<Pixels>) -> f32 {
        if natural.width <= px(0.) || natural.height <= px(0.) {
            return 1.;
        }
        (viewport.size.width / natural.width)
            .min(viewport.size.height / natural.height)
            .clamp(0.01, 1.)
    }

    pub(super) fn scale(&self, fit: f32) -> f32 {
        self.scale.unwrap_or(fit)
    }

    pub(super) fn percentage(&self, viewport: Bounds<Pixels>, natural: Size<Pixels>) -> f32 {
        self.scale(Self::fit_scale(viewport, natural)) * 100.
    }

    pub(super) fn picture_bounds(
        &self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
    ) -> Bounds<Pixels> {
        let fit = Self::fit_scale(viewport, natural);
        let scale = self.scale(fit);
        let size = size(natural.width * scale, natural.height * scale);
        let centered = point(
            viewport.left() + (viewport.size.width - size.width) / 2.,
            viewport.top() + (viewport.size.height - size.height) / 2.,
        );
        let origin = if self.scale.is_some() {
            centered + self.pan
        } else {
            centered
        };
        Bounds { origin, size }
    }

    pub(super) fn zoom_to(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
        new_scale: f32,
    ) {
        let fit = Self::fit_scale(viewport, natural);
        if new_scale <= fit + 0.0001 {
            self.reset();
            return;
        }
        let new_scale = new_scale.min(MAX_SCALE.max(fit));
        let current = self.picture_bounds(viewport, natural);
        if current.size.width <= px(0.) || current.size.height <= px(0.) {
            return;
        }
        let relative_x = (pointer.x - current.left()) / current.size.width;
        let relative_y = (pointer.y - current.top()) / current.size.height;
        let new_size = size(natural.width * new_scale, natural.height * new_scale);
        let centered = point(
            viewport.left() + (viewport.size.width - new_size.width) / 2.,
            viewport.top() + (viewport.size.height - new_size.height) / 2.,
        );
        let origin = point(
            pointer.x - relative_x * new_size.width,
            pointer.y - relative_y * new_size.height,
        );
        self.scale = Some(new_scale);
        self.pan = origin - centered;
    }

    fn zoom_by(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
        factor: f32,
    ) {
        let fit = Self::fit_scale(viewport, natural);
        let current = self.scale(fit);
        let factor = factor.max(MIN_ZOOM_FACTOR);
        self.zoom_to(viewport, natural, pointer, current * factor);
    }

    pub(super) fn zoom_in(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
    ) {
        let anchor = self.zoom_anchor(viewport, natural, pointer);
        self.zoom_by(viewport, natural, anchor, ZOOM_STEP);
    }

    pub(super) fn zoom_out(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
    ) {
        let anchor = self.zoom_anchor(viewport, natural, pointer);
        self.zoom_by(viewport, natural, anchor, 1. / ZOOM_STEP);
    }

    /// The point that stays in place: the pointer, or the middle of the view if the pointer is
    /// beside the picture, which would push the picture out of the view.
    fn zoom_anchor(
        &self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
    ) -> Point<Pixels> {
        if self
            .picture_bounds(viewport, natural)
            .intersect(&viewport)
            .contains(&pointer)
        {
            pointer
        } else {
            viewport.center()
        }
    }

    pub(super) fn zoom_from_wheel(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
        delta_y: Pixels,
    ) {
        if delta_y == px(0.) {
            return;
        }
        let factor = (delta_y.as_f32() / WHEEL_ZOOM_SENSITIVITY).exp();
        let anchor = self.zoom_anchor(viewport, natural, pointer);
        self.zoom_by(viewport, natural, anchor, factor);
    }

    pub(super) fn zoom_from_pinch(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        pointer: Point<Pixels>,
        delta: f32,
    ) {
        let anchor = self.zoom_anchor(viewport, natural, pointer);
        self.zoom_by(viewport, natural, anchor, 1. + delta);
    }

    pub(super) fn toggle_actual_size(&mut self) {
        if self.scale.is_none() {
            self.scale = Some(1.);
            self.pan = Point::default();
        } else {
            self.reset();
        }
    }

    pub(super) fn pan_by(
        &mut self,
        viewport: Bounds<Pixels>,
        natural: Size<Pixels>,
        delta: Point<Pixels>,
    ) -> bool {
        if self.scale.is_none() || (delta.x == px(0.) && delta.y == px(0.)) {
            return false;
        }
        let size = self.picture_bounds(viewport, natural).size;
        let centered = point(
            viewport.left() + (viewport.size.width - size.width) / 2.,
            viewport.top() + (viewport.size.height - size.height) / 2.,
        );
        let desired = centered + self.pan + delta;
        let origin = point(
            clamp_origin(desired.x, viewport.left(), viewport.right(), size.width),
            clamp_origin(desired.y, viewport.top(), viewport.bottom(), size.height),
        );
        let pan = origin - centered;
        if pan == self.pan {
            return false;
        }
        self.pan = pan;
        true
    }
}

fn clamp_origin(origin: Pixels, start: Pixels, end: Pixels, size: Pixels) -> Pixels {
    let span = end - start;
    let (min, max) = if size <= span {
        (start, end - size)
    } else {
        (end - size, start)
    };
    if origin < min {
        min
    } else if origin > max {
        max
    } else {
        origin
    }
}
