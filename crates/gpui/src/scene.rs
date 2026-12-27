#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1620 lines")
)]
// todo("windows"): remove
#![cfg_attr(windows, allow(dead_code))]

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    AtlasTextureId, AtlasTile, Background, Bounds, CompositedOrbit, ContentMask, Corners, Edges,
    Hsla, Pixels, Point, Radians, ScaledPixels, Size, bounds_tree::BoundsTree, point, px,
};
use std::{
    fmt::Debug,
    iter::Peekable,
    mem,
    ops::{Add, Range, Sub},
    slice,
    time::Duration,
};

#[allow(non_camel_case_types, unused)]
#[expect(missing_docs)]
pub type PathVertex_ScaledPixels = PathVertex<ScaledPixels>;

#[expect(missing_docs)]
pub type DrawOrder = u32;

/// A boolean stored as a `u32` so that GPU-facing structs contain no
/// compiler-inserted padding bytes, which would be undefined behavior to
/// reinterpret as `&[u8]` when writing instance buffers. Guaranteed to be
/// `0` or `1` by construction; shaders read it as a `u32`/`uint`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct PaddedBool32(u32);

impl From<bool> for PaddedBool32 {
    fn from(value: bool) -> Self {
        PaddedBool32(value as u32)
    }
}

#[derive(Default)]
#[expect(missing_docs)]
pub struct Scene {
    pub(crate) paint_operations: Vec<PaintOperation>,
    primitive_bounds: BoundsTree<ScaledPixels>,
    layer_stack: Vec<DrawOrder>,
    pub backdrops: Vec<Backdrop>,
    pub shadows: Vec<Shadow>,
    pub quads: Vec<Quad>,
    pub paths: Vec<Path<ScaledPixels>>,
    pub underlines: Vec<Underline>,
    pub monochrome_sprites: Vec<MonochromeSprite>,
    pub subpixel_sprites: Vec<SubpixelSprite>,
    pub polychrome_sprites: Vec<PolychromeSprite>,
    pub surfaces: Vec<PaintSurface>,
    orbiting_quads: Vec<OrbitingQuad>,
}

#[expect(missing_docs)]
impl Scene {
    pub fn clear(&mut self) {
        self.paint_operations.clear();
        self.primitive_bounds.clear();
        self.layer_stack.clear();
        self.backdrops.clear();
        self.paths.clear();
        self.shadows.clear();
        self.quads.clear();
        self.underlines.clear();
        self.monochrome_sprites.clear();
        self.subpixel_sprites.clear();
        self.polychrome_sprites.clear();
        self.surfaces.clear();
        self.orbiting_quads.clear();
    }

    pub fn len(&self) -> usize {
        self.paint_operations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paint_operations.is_empty()
    }

    pub fn push_layer(&mut self, bounds: Bounds<ScaledPixels>) {
        let order = self.primitive_bounds.insert(bounds);
        self.layer_stack.push(order);
        self.paint_operations
            .push(PaintOperation::StartLayer(bounds));
    }

    pub fn pop_layer(&mut self) {
        self.layer_stack.pop();
        self.paint_operations.push(PaintOperation::EndLayer);
    }

    pub fn insert_primitive(&mut self, primitive: impl Into<Primitive>) {
        let mut primitive = primitive.into();
        let clipped_bounds = primitive
            .bounds()
            .intersect(&primitive.content_mask().bounds);

        if clipped_bounds.is_empty() {
            return;
        }

        let order = self.draw_order(clipped_bounds);
        match &mut primitive {
            Primitive::Backdrop(backdrop) => {
                backdrop.order = order;
                self.backdrops.push(*backdrop);
            }
            Primitive::Shadow(shadow) => {
                shadow.order = order;
                self.shadows.push(*shadow);
            }
            Primitive::Quad(quad) => {
                quad.order = order;
                self.quads.push(*quad);
            }
            Primitive::Path(path) => {
                path.order = order;
                path.id = PathId(self.paths.len());
                self.paths.push(path.clone());
            }
            Primitive::Underline(underline) => {
                underline.order = order;
                self.underlines.push(*underline);
            }
            Primitive::MonochromeSprite(sprite) => {
                sprite.order = order;
                self.monochrome_sprites.push(*sprite);
            }
            Primitive::SubpixelSprite(sprite) => {
                sprite.order = order;
                self.subpixel_sprites.push(*sprite);
            }
            Primitive::PolychromeSprite(sprite) => {
                sprite.order = order;
                self.polychrome_sprites.push(*sprite);
            }
            Primitive::Surface(surface) => {
                surface.order = order;
                self.surfaces.push(surface.clone());
            }
        }
        self.paint_operations
            .push(PaintOperation::Primitive(primitive));
    }

    fn draw_order(&mut self, clipped_bounds: Bounds<ScaledPixels>) -> DrawOrder {
        self.layer_stack
            .last()
            .copied()
            .unwrap_or_else(|| self.primitive_bounds.insert(clipped_bounds))
    }

    pub(crate) fn insert_orbiting_quad(&mut self, mut quad: Quad, orbit: ScaledOrbit) {
        if orbit.period.is_zero() {
            self.insert_primitive(quad);
            return;
        }

        let clipped_reach = orbit
            .reach(quad.bounds)
            .intersect(&quad.content_mask.bounds);
        if clipped_reach.is_empty() {
            return;
        }

        quad.order = self.draw_order(clipped_reach);
        self.orbiting_quads.push(OrbitingQuad {
            order: quad.order,
            index: self.quads.len(),
            preceding_quads: 0,
            rest_origin: quad.bounds.origin,
            orbit,
            composited: None,
        });
        self.quads.push(quad);
        self.paint_operations
            .push(PaintOperation::OrbitingQuad { quad, orbit });
    }

    pub(crate) fn has_orbits(&self) -> bool {
        !self.orbiting_quads.is_empty()
    }

    pub(crate) fn hand_over_orbits(
        &mut self,
        scale_factor: f32,
        handed_over: &mut Vec<CompositedOrbit>,
    ) {
        for position in (0..self.orbiting_quads.len()).rev() {
            let composited = self.composited_orbit(position, scale_factor);
            if let Some(orbiting) = self.orbiting_quads.get_mut(position) {
                orbiting.composited = composited;
            }
        }

        let mut composited_indices = self
            .orbiting_quads
            .iter()
            .filter(|orbiting| orbiting.composited.is_some())
            .map(|orbiting| orbiting.index)
            .peekable();
        let mut index = 0;
        self.quads.retain(|_| {
            let kept = composited_indices.next_if_eq(&index).is_none();
            index += 1;
            kept
        });

        let mut removed = 0;
        self.orbiting_quads
            .retain_mut(|orbiting| match orbiting.composited.take() {
                Some(composited) => {
                    handed_over.push(composited);
                    removed += 1;
                    false
                }
                None => {
                    orbiting.index -= removed;
                    true
                }
            });
    }

    fn composited_orbit(&self, position: usize, scale_factor: f32) -> Option<CompositedOrbit> {
        let (orbiting, above) = self.orbiting_quads.get(position..)?.split_first()?;
        let quad = self.quads.get(orbiting.index)?;
        let color = quad.background.as_solid()?;
        let radii = &quad.corner_radii;
        let corner_radius = radii.top_left;
        let uniform_radius = radii.top_right == corner_radius
            && radii.bottom_right == corner_radius
            && radii.bottom_left == corner_radius;
        let visible_border =
            !quad.border_color.is_transparent() && quad.border_widths != Edges::default();
        if !uniform_radius || visible_border {
            return None;
        }

        let reach = orbiting.orbit.reach(quad.bounds);
        let mask = &quad.content_mask;
        if !rounded_bounds_contain(mask.bounds, &mask.corner_radii, reach)
            || self.is_painted_over(orbiting, above, reach)
        {
            return None;
        }

        let to_pixels = |value: ScaledPixels| px(value.0 / scale_factor);
        Some(CompositedOrbit {
            bounds: quad.bounds.map(to_pixels),
            corner_radius: to_pixels(corner_radius),
            color,
            orbit: orbiting.orbit.unscale(scale_factor),
        })
    }

    fn is_painted_over(
        &self,
        orbiting: &OrbitingQuad,
        above: &[OrbitingQuad],
        reach: Bounds<ScaledPixels>,
    ) -> bool {
        let order = orbiting.order;
        let overlaps = |bounds: &Bounds<ScaledPixels>, mask: &ContentMask<ScaledPixels>| {
            !bounds.intersect(&mask.bounds).intersect(&reach).is_empty()
        };

        above.iter().any(|other| {
            other.composited.is_none()
                && self.quads.get(other.index).is_some_and(|quad| {
                    overlaps(&other.orbit.reach(quad.bounds), &quad.content_mask)
                })
        }) || self
            .quads
            .iter()
            .enumerate()
            .skip(orbiting.index + 1)
            .any(|(index, quad)| {
                overlaps(&quad.bounds, &quad.content_mask)
                    && !quad.paints_nothing_in(reach)
                    && !above.iter().any(|other| other.index == index)
            })
            || self
                .backdrops
                .iter()
                .rev()
                .take_while(|backdrop| backdrop.order > order)
                .any(|backdrop| overlaps(&backdrop.bounds, &backdrop.content_mask))
            || self
                .shadows
                .iter()
                .rev()
                .take_while(|shadow| shadow.order > order)
                .any(|shadow| {
                    let blurred = shadow
                        .bounds
                        .dilate(ScaledPixels(3. * shadow.blur_radius.0));
                    overlaps(&blurred, &shadow.content_mask)
                })
            || self
                .paths
                .iter()
                .rev()
                .take_while(|path| path.order >= order)
                .any(|path| overlaps(&path.bounds, &path.content_mask))
            || self
                .underlines
                .iter()
                .rev()
                .take_while(|underline| underline.order >= order)
                .any(|underline| overlaps(&underline.bounds, &underline.content_mask))
            || self
                .monochrome_sprites
                .iter()
                .rev()
                .take_while(|sprite| sprite.order >= order)
                .any(|sprite| overlaps(&sprite.bounds, &sprite.content_mask))
            || self
                .subpixel_sprites
                .iter()
                .rev()
                .take_while(|sprite| sprite.order >= order)
                .any(|sprite| overlaps(&sprite.bounds, &sprite.content_mask))
            || self
                .polychrome_sprites
                .iter()
                .rev()
                .take_while(|sprite| sprite.order >= order)
                .any(|sprite| overlaps(&sprite.bounds, &sprite.content_mask))
            || self
                .surfaces
                .iter()
                .rev()
                .take_while(|surface| surface.order >= order)
                .any(|surface| overlaps(&surface.bounds, &surface.content_mask))
    }

    pub(crate) fn advance_orbits(&mut self, time: Duration) {
        for orbiting in &self.orbiting_quads {
            if let Some(quad) = self.quads.get_mut(orbiting.index) {
                quad.bounds.origin = orbiting.rest_origin + orbiting.orbit.displacement(time);
            }
        }
    }

    fn index_orbiting_quads(&mut self) {
        if self.orbiting_quads.is_empty() {
            return;
        }

        self.orbiting_quads
            .sort_unstable_by_key(|orbiting| (orbiting.order, orbiting.index));
        for (index, quad) in self.quads.iter().enumerate() {
            let following = self.orbiting_quads.partition_point(|orbiting| {
                (orbiting.order, orbiting.index) <= (quad.order, index)
            });
            if let Some(orbiting) = self.orbiting_quads.get_mut(following) {
                orbiting.preceding_quads += 1;
            }
        }

        let mut sorted_index = 0;
        for orbiting in &mut self.orbiting_quads {
            sorted_index += mem::take(&mut orbiting.preceding_quads);
            orbiting.index = sorted_index;
        }
    }

    pub fn replay(&mut self, range: Range<usize>, prev_scene: &Scene) {
        for operation in &prev_scene.paint_operations[range] {
            match operation {
                PaintOperation::Primitive(primitive) => self.insert_primitive(primitive.clone()),
                PaintOperation::OrbitingQuad { quad, orbit } => {
                    self.insert_orbiting_quad(*quad, *orbit)
                }
                PaintOperation::StartLayer(bounds) => self.push_layer(*bounds),
                PaintOperation::EndLayer => self.pop_layer(),
            }
        }
    }

    pub fn finish(&mut self) {
        self.backdrops.sort_by_key(|backdrop| backdrop.order);
        self.shadows.sort_by_key(|shadow| shadow.order);
        self.index_orbiting_quads();
        self.quads.sort_by_key(|quad| quad.order);
        self.paths.sort_by_key(|path| path.order);
        self.underlines.sort_by_key(|underline| underline.order);
        self.monochrome_sprites
            .sort_by_key(|sprite| (sprite.order, sprite.tile.tile_id));
        self.subpixel_sprites
            .sort_by_key(|sprite| (sprite.order, sprite.tile.tile_id));
        self.polychrome_sprites
            .sort_by_key(|sprite| (sprite.order, sprite.tile.tile_id));
        self.surfaces.sort_by_key(|surface| surface.order);
    }

    pub fn batches(&self) -> impl Iterator<Item = PrimitiveBatch> + '_ {
        BatchIterator {
            backdrops_start: 0,
            backdrops_iter: self.backdrops.iter().peekable(),
            shadows_start: 0,
            shadows_iter: self.shadows.iter().peekable(),
            quads_start: 0,
            quads_iter: self.quads.iter().peekable(),
            paths_start: 0,
            paths_iter: self.paths.iter().peekable(),
            underlines_start: 0,
            underlines_iter: self.underlines.iter().peekable(),
            monochrome_sprites_start: 0,
            monochrome_sprites_iter: self.monochrome_sprites.iter().peekable(),
            subpixel_sprites_start: 0,
            subpixel_sprites_iter: self.subpixel_sprites.iter().peekable(),
            polychrome_sprites_start: 0,
            polychrome_sprites_iter: self.polychrome_sprites.iter().peekable(),
            surfaces_start: 0,
            surfaces_iter: self.surfaces.iter().peekable(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Default)]
pub(crate) enum PrimitiveKind {
    // A backdrop blurs what lies behind its element, so it draws before anything else of the
    // same order.
    Backdrop,
    Shadow,
    #[default]
    Quad,
    Path,
    Underline,
    MonochromeSprite,
    SubpixelSprite,
    PolychromeSprite,
    Surface,
}

pub(crate) enum PaintOperation {
    Primitive(Primitive),
    OrbitingQuad { quad: Quad, orbit: ScaledOrbit },
    StartLayer(Bounds<ScaledPixels>),
    EndLayer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(missing_docs)]
pub struct Orbit {
    pub radius: Point<Pixels>,
    pub period: Duration,
    pub phase: f32,
}

impl Orbit {
    pub(crate) fn scale(&self, factor: f32) -> ScaledOrbit {
        ScaledOrbit {
            radius: self.radius.scale(factor),
            period: self.period,
            phase: self.phase,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ScaledOrbit {
    radius: Point<ScaledPixels>,
    period: Duration,
    phase: f32,
}

impl ScaledOrbit {
    fn reach(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        let horizontal = ScaledPixels(self.radius.x.0.abs());
        let vertical = ScaledPixels(self.radius.y.0.abs());
        bounds.extend(Edges {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        })
    }

    fn unscale(&self, factor: f32) -> Orbit {
        Orbit {
            radius: self.radius.map(|value| px(value.0 / factor)),
            period: self.period,
            phase: self.phase,
        }
    }

    fn displacement(&self, time: Duration) -> Point<ScaledPixels> {
        let period = self.period.as_nanos();
        let turn = (time.as_nanos() % period) as f64 / period as f64;
        let angle = std::f32::consts::TAU * turn as f32 + self.phase;
        point(
            ScaledPixels(self.radius.x.0 * angle.cos()),
            ScaledPixels(self.radius.y.0 * angle.sin()),
        )
    }
}

struct OrbitingQuad {
    order: DrawOrder,
    index: usize,
    preceding_quads: usize,
    rest_origin: Point<ScaledPixels>,
    orbit: ScaledOrbit,
    composited: Option<CompositedOrbit>,
}

fn rounded_bounds_contain(
    bounds: Bounds<ScaledPixels>,
    radii: &Corners<ScaledPixels>,
    area: Bounds<ScaledPixels>,
) -> bool {
    let left = area.left() - bounds.left();
    let top = area.top() - bounds.top();
    let right = bounds.right() - area.right();
    let bottom = bounds.bottom() - area.bottom();
    [
        (left, top, radii.top_left),
        (right, top, radii.top_right),
        (right, bottom, radii.bottom_right),
        (left, bottom, radii.bottom_left),
    ]
    .into_iter()
    .all(|(horizontal, vertical, radius)| {
        let (horizontal, vertical, radius) = (horizontal.0, vertical.0, radius.0);
        let beside_the_corner = horizontal >= radius || vertical >= radius;
        let inside_the_arc =
            (radius - horizontal).powi(2) + (radius - vertical).powi(2) <= radius.powi(2);
        horizontal >= 0. && vertical >= 0. && (beside_the_corner || inside_the_arc)
    })
}

#[derive(Clone)]
#[expect(missing_docs)]
pub enum Primitive {
    Backdrop(Backdrop),
    Shadow(Shadow),
    Quad(Quad),
    Path(Path<ScaledPixels>),
    Underline(Underline),
    MonochromeSprite(MonochromeSprite),
    SubpixelSprite(SubpixelSprite),
    PolychromeSprite(PolychromeSprite),
    Surface(PaintSurface),
}

#[expect(missing_docs)]
impl Primitive {
    pub fn bounds(&self) -> &Bounds<ScaledPixels> {
        match self {
            Primitive::Backdrop(backdrop) => &backdrop.bounds,
            Primitive::Shadow(shadow) => &shadow.bounds,
            Primitive::Quad(quad) => &quad.bounds,
            Primitive::Path(path) => &path.bounds,
            Primitive::Underline(underline) => &underline.bounds,
            Primitive::MonochromeSprite(sprite) => &sprite.bounds,
            Primitive::SubpixelSprite(sprite) => &sprite.bounds,
            Primitive::PolychromeSprite(sprite) => &sprite.bounds,
            Primitive::Surface(surface) => &surface.bounds,
        }
    }

    pub fn content_mask(&self) -> &ContentMask<ScaledPixels> {
        match self {
            Primitive::Backdrop(backdrop) => &backdrop.content_mask,
            Primitive::Shadow(shadow) => &shadow.content_mask,
            Primitive::Quad(quad) => &quad.content_mask,
            Primitive::Path(path) => &path.content_mask,
            Primitive::Underline(underline) => &underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &sprite.content_mask,
            Primitive::Surface(surface) => &surface.content_mask,
        }
    }
}

struct BatchIterator<'a> {
    backdrops_start: usize,
    backdrops_iter: Peekable<slice::Iter<'a, Backdrop>>,
    shadows_start: usize,
    shadows_iter: Peekable<slice::Iter<'a, Shadow>>,
    quads_start: usize,
    quads_iter: Peekable<slice::Iter<'a, Quad>>,
    paths_start: usize,
    paths_iter: Peekable<slice::Iter<'a, Path<ScaledPixels>>>,
    underlines_start: usize,
    underlines_iter: Peekable<slice::Iter<'a, Underline>>,
    monochrome_sprites_start: usize,
    monochrome_sprites_iter: Peekable<slice::Iter<'a, MonochromeSprite>>,
    subpixel_sprites_start: usize,
    subpixel_sprites_iter: Peekable<slice::Iter<'a, SubpixelSprite>>,
    polychrome_sprites_start: usize,
    polychrome_sprites_iter: Peekable<slice::Iter<'a, PolychromeSprite>>,
    surfaces_start: usize,
    surfaces_iter: Peekable<slice::Iter<'a, PaintSurface>>,
}

impl<'a> Iterator for BatchIterator<'a> {
    type Item = PrimitiveBatch;

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn next(&mut self) -> Option<Self::Item> {
        let mut orders_and_kinds = [
            (
                self.backdrops_iter.peek().map(|backdrop| backdrop.order),
                PrimitiveKind::Backdrop,
            ),
            (
                self.shadows_iter.peek().map(|s| s.order),
                PrimitiveKind::Shadow,
            ),
            (self.quads_iter.peek().map(|q| q.order), PrimitiveKind::Quad),
            (self.paths_iter.peek().map(|q| q.order), PrimitiveKind::Path),
            (
                self.underlines_iter.peek().map(|u| u.order),
                PrimitiveKind::Underline,
            ),
            (
                self.monochrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::MonochromeSprite,
            ),
            (
                self.subpixel_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::SubpixelSprite,
            ),
            (
                self.polychrome_sprites_iter.peek().map(|s| s.order),
                PrimitiveKind::PolychromeSprite,
            ),
            (
                self.surfaces_iter.peek().map(|s| s.order),
                PrimitiveKind::Surface,
            ),
        ];
        orders_and_kinds.sort_by_key(|(order, kind)| (order.unwrap_or(u32::MAX), *kind));

        let first = orders_and_kinds[0];
        let second = orders_and_kinds[1];
        let (batch_kind, max_order_and_kind) = if first.0.is_some() {
            (first.1, (second.0.unwrap_or(u32::MAX), second.1))
        } else {
            return None;
        };

        match batch_kind {
            PrimitiveKind::Backdrop => {
                let backdrops_start = self.backdrops_start;
                let mut backdrops_end = backdrops_start + 1;
                self.backdrops_iter.next();
                while self
                    .backdrops_iter
                    .next_if(|backdrop| (backdrop.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    backdrops_end += 1;
                }
                self.backdrops_start = backdrops_end;
                Some(PrimitiveBatch::Backdrops(backdrops_start..backdrops_end))
            }
            PrimitiveKind::Shadow => {
                let shadows_start = self.shadows_start;
                let mut shadows_end = shadows_start + 1;
                self.shadows_iter.next();
                while self
                    .shadows_iter
                    .next_if(|shadow| (shadow.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    shadows_end += 1;
                }
                self.shadows_start = shadows_end;
                Some(PrimitiveBatch::Shadows(shadows_start..shadows_end))
            }
            PrimitiveKind::Quad => {
                let quads_start = self.quads_start;
                let mut quads_end = quads_start + 1;
                self.quads_iter.next();
                while self
                    .quads_iter
                    .next_if(|quad| (quad.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    quads_end += 1;
                }
                self.quads_start = quads_end;
                Some(PrimitiveBatch::Quads(quads_start..quads_end))
            }
            PrimitiveKind::Path => {
                let paths_start = self.paths_start;
                let mut paths_end = paths_start + 1;
                self.paths_iter.next();
                while self
                    .paths_iter
                    .next_if(|path| (path.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    paths_end += 1;
                }
                self.paths_start = paths_end;
                Some(PrimitiveBatch::Paths(paths_start..paths_end))
            }
            PrimitiveKind::Underline => {
                let underlines_start = self.underlines_start;
                let mut underlines_end = underlines_start + 1;
                self.underlines_iter.next();
                while self
                    .underlines_iter
                    .next_if(|underline| (underline.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    underlines_end += 1;
                }
                self.underlines_start = underlines_end;
                Some(PrimitiveBatch::Underlines(underlines_start..underlines_end))
            }
            PrimitiveKind::MonochromeSprite => {
                let texture_id = self.monochrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.monochrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.monochrome_sprites_iter.next();
                while self
                    .monochrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.monochrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::MonochromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::SubpixelSprite => {
                let texture_id = self.subpixel_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.subpixel_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.subpixel_sprites_iter.next();
                while self
                    .subpixel_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.subpixel_sprites_start = sprites_end;
                Some(PrimitiveBatch::SubpixelSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::PolychromeSprite => {
                let texture_id = self.polychrome_sprites_iter.peek().unwrap().tile.texture_id;
                let sprites_start = self.polychrome_sprites_start;
                let mut sprites_end = sprites_start + 1;
                self.polychrome_sprites_iter.next();
                while self
                    .polychrome_sprites_iter
                    .next_if(|sprite| {
                        (sprite.order, batch_kind) < max_order_and_kind
                            && sprite.tile.texture_id == texture_id
                    })
                    .is_some()
                {
                    sprites_end += 1;
                }
                self.polychrome_sprites_start = sprites_end;
                Some(PrimitiveBatch::PolychromeSprites {
                    texture_id,
                    range: sprites_start..sprites_end,
                })
            }
            PrimitiveKind::Surface => {
                let surfaces_start = self.surfaces_start;
                let mut surfaces_end = surfaces_start + 1;
                self.surfaces_iter.next();
                while self
                    .surfaces_iter
                    .next_if(|surface| (surface.order, batch_kind) < max_order_and_kind)
                    .is_some()
                {
                    surfaces_end += 1;
                }
                self.surfaces_start = surfaces_end;
                Some(PrimitiveBatch::Surfaces(surfaces_start..surfaces_end))
            }
        }
    }
}

#[derive(Debug)]
#[allow(missing_docs)]
pub enum PrimitiveBatch {
    Backdrops(Range<usize>),
    Shadows(Range<usize>),
    Quads(Range<usize>),
    Paths(Range<usize>),
    Underlines(Range<usize>),
    MonochromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    SubpixelSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    PolychromeSprites {
        texture_id: AtlasTextureId,
        range: Range<usize>,
    },
    Surfaces(Range<usize>),
}

impl PrimitiveBatch {
    #[expect(missing_docs)]
    pub fn label(&self) -> String {
        match self {
            Self::Backdrops(range) => format!("backdrops ({})", range.len()),
            Self::Shadows(range) => format!("shadows ({})", range.len()),
            Self::Quads(range) => format!("quads ({})", range.len()),
            Self::Paths(range) => format!("paths ({})", range.len()),
            Self::Underlines(range) => format!("underlines ({})", range.len()),
            Self::MonochromeSprites { texture_id, range } => {
                format!(
                    "monochrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::SubpixelSprites { texture_id, range } => {
                format!(
                    "subpixel sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::PolychromeSprites { texture_id, range } => {
                format!(
                    "polychrome sprites ({}) on atlas {}",
                    range.len(),
                    texture_id.index
                )
            }
            Self::Surfaces(range) => format!("surfaces ({})", range.len()),
        }
    }
}

#[derive(Default, Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Quad {
    pub order: DrawOrder,
    pub border_style: BorderStyle,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub background: Background,
    pub border_color: Hsla,
    pub corner_radii: Corners<ScaledPixels>,
    pub border_widths: Edges<ScaledPixels>,
}

impl Quad {
    fn paints_nothing_in(&self, area: Bounds<ScaledPixels>) -> bool {
        const ANTIALIASING: ScaledPixels = ScaledPixels(1.);
        let widths = &self.border_widths;
        let inside_border = Bounds::from_corners(
            self.bounds.origin + point(widths.left + ANTIALIASING, widths.top + ANTIALIASING),
            self.bounds.bottom_right()
                - point(widths.right + ANTIALIASING, widths.bottom + ANTIALIASING),
        );
        self.background.is_transparent()
            && (self.border_color.is_transparent()
                || *widths == Edges::default()
                || rounded_bounds_contain(inside_border, &self.corner_radii, area))
    }
}

impl From<Quad> for Primitive {
    fn from(quad: Quad) -> Self {
        Primitive::Quad(quad)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Underline {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub thickness: ScaledPixels,
    pub wavy: PaddedBool32,
}

impl From<Underline> for Primitive {
    fn from(underline: Underline) -> Self {
        Primitive::Underline(underline)
    }
}

/// Blurs what is already drawn behind `bounds`, clipped to its rounded corners.
#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Backdrop {
    pub order: DrawOrder,
    /// How far the blur reaches: twice the standard deviation of the Gaussian it approximates.
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    /// How much of the blurred backdrop shows, from 0 to 1: the opacity of the element, so a
    /// fading element fades its glass with its content.
    pub opacity: f32,
}

impl From<Backdrop> for Primitive {
    fn from(backdrop: Backdrop) -> Self {
        Primitive::Backdrop(backdrop)
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Shadow {
    pub order: DrawOrder,
    pub blur_radius: ScaledPixels,
    pub bounds: Bounds<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub element_bounds: Bounds<ScaledPixels>,
    pub element_corner_radii: Corners<ScaledPixels>,
    /// 0 = drop shadow (rendered outside the element), 1 = inset shadow (rendered inside).
    pub inset: u32,
    /// 1 keeps a drop shadow out from under its element, as CSS does, so a translucent
    /// element doesn't show its own shadow through it.
    pub outside_element: u32,
}

impl From<Shadow> for Primitive {
    fn from(shadow: Shadow) -> Self {
        Primitive::Shadow(shadow)
    }
}

/// The style of a border.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(C)]
pub enum BorderStyle {
    /// A solid border.
    #[default]
    Solid = 0,
    /// A dashed border.
    Dashed = 1,
}

/// A data type representing a 2 dimensional transformation that can be applied to an element.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct TransformationMatrix {
    /// 2x2 matrix containing rotation and scale,
    /// stored row-major
    pub rotation_scale: [[f32; 2]; 2],
    /// translation vector
    pub translation: [f32; 2],
}

impl Eq for TransformationMatrix {}

impl TransformationMatrix {
    /// The unit matrix, has no effect.
    pub fn unit() -> Self {
        Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [0.0, 0.0],
        }
    }

    /// Move the origin by a given point
    pub fn translate(mut self, point: Point<ScaledPixels>) -> Self {
        self.compose(Self {
            rotation_scale: [[1.0, 0.0], [0.0, 1.0]],
            translation: [point.x.0, point.y.0],
        })
    }

    /// Clockwise rotation in radians around the origin
    pub fn rotate(self, angle: Radians) -> Self {
        self.compose(Self {
            rotation_scale: [
                [angle.0.cos(), -angle.0.sin()],
                [angle.0.sin(), angle.0.cos()],
            ],
            translation: [0.0, 0.0],
        })
    }

    /// Scale around the origin
    pub fn scale(self, size: Size<f32>) -> Self {
        self.compose(Self {
            rotation_scale: [[size.width, 0.0], [0.0, size.height]],
            translation: [0.0, 0.0],
        })
    }

    /// Perform matrix multiplication with another transformation
    /// to produce a new transformation that is the result of
    /// applying both transformations: first, `other`, then `self`.
    #[inline]
    pub fn compose(self, other: TransformationMatrix) -> TransformationMatrix {
        if other == Self::unit() {
            return self;
        }
        // Perform matrix multiplication
        TransformationMatrix {
            rotation_scale: [
                [
                    self.rotation_scale[0][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][0],
                    self.rotation_scale[0][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[0][1] * other.rotation_scale[1][1],
                ],
                [
                    self.rotation_scale[1][0] * other.rotation_scale[0][0]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][0],
                    self.rotation_scale[1][0] * other.rotation_scale[0][1]
                        + self.rotation_scale[1][1] * other.rotation_scale[1][1],
                ],
            ],
            translation: [
                self.translation[0]
                    + self.rotation_scale[0][0] * other.translation[0]
                    + self.rotation_scale[0][1] * other.translation[1],
                self.translation[1]
                    + self.rotation_scale[1][0] * other.translation[0]
                    + self.rotation_scale[1][1] * other.translation[1],
            ],
        }
    }

    /// Apply transformation to a point, mainly useful for debugging
    pub fn apply(&self, point: Point<Pixels>) -> Point<Pixels> {
        let input = [point.x.0, point.y.0];
        let mut output = self.translation;
        for (i, output_cell) in output.iter_mut().enumerate() {
            for (k, input_cell) in input.iter().enumerate() {
                *output_cell += self.rotation_scale[i][k] * *input_cell;
            }
        }
        Point::new(output[0].into(), output[1].into())
    }
}

impl Default for TransformationMatrix {
    fn default() -> Self {
        Self::unit()
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct MonochromeSprite {
    pub order: DrawOrder,
    pub pad: u32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub tile: AtlasTile,
    pub transformation: TransformationMatrix,
}

impl From<MonochromeSprite> for Primitive {
    fn from(sprite: MonochromeSprite) -> Self {
        Primitive::MonochromeSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct SubpixelSprite {
    pub order: DrawOrder,
    pub pad: u32, // align to 8 bytes
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub color: Hsla,
    pub tile: AtlasTile,
    pub transformation: TransformationMatrix,
}

impl From<SubpixelSprite> for Primitive {
    fn from(sprite: SubpixelSprite) -> Self {
        Primitive::SubpixelSprite(sprite)
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PolychromeSprite {
    pub order: DrawOrder,
    pub pad: u32,
    pub grayscale: PaddedBool32,
    pub opacity: f32,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub tile: AtlasTile,
}

impl From<PolychromeSprite> for Primitive {
    fn from(sprite: PolychromeSprite) -> Self {
        Primitive::PolychromeSprite(sprite)
    }
}

#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct PaintSurface {
    pub order: DrawOrder,
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub image_buffer: core_video::pixel_buffer::CVPixelBuffer,
}

impl From<PaintSurface> for Primitive {
    fn from(surface: PaintSurface) -> Self {
        Primitive::Surface(surface)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs)]
pub struct PathId(pub usize);

/// A line made up of a series of vertices and control points.
#[derive(Clone, Debug)]
#[expect(missing_docs)]
pub struct Path<P: Clone + Debug + Default + PartialEq> {
    pub id: PathId,
    pub order: DrawOrder,
    pub bounds: Bounds<P>,
    pub content_mask: ContentMask<P>,
    pub vertices: Vec<PathVertex<P>>,
    pub color: Background,
    start: Point<P>,
    current: Point<P>,
    contour_count: usize,
}

impl Path<Pixels> {
    /// Create a new path with the given starting point.
    pub fn new(start: Point<Pixels>) -> Self {
        Self {
            id: PathId(0),
            order: DrawOrder::default(),
            vertices: Vec::new(),
            start,
            current: start,
            bounds: Bounds {
                origin: start,
                size: Default::default(),
            },
            content_mask: Default::default(),
            color: Default::default(),
            contour_count: 0,
        }
    }

    /// Scale this path by the given factor.
    pub fn scale(&self, factor: f32) -> Path<ScaledPixels> {
        Path {
            id: self.id,
            order: self.order,
            bounds: self.bounds.scale(factor),
            content_mask: self.content_mask.scale(factor),
            vertices: self
                .vertices
                .iter()
                .map(|vertex| vertex.scale(factor))
                .collect(),
            start: self.start.map(|start| start.scale(factor)),
            current: self.current.scale(factor),
            contour_count: self.contour_count,
            color: self.color,
        }
    }

    /// Move the start, current point to the given point.
    pub fn move_to(&mut self, to: Point<Pixels>) {
        self.contour_count += 1;
        self.start = to;
        self.current = to;
    }

    /// Draw a straight line from the current point to the given point.
    pub fn line_to(&mut self, to: Point<Pixels>) {
        self.contour_count += 1;
        if self.contour_count > 1 {
            self.push_triangle(
                (self.start, self.current, to),
                (point(0., 1.), point(0., 1.), point(0., 1.)),
            );
        }
        self.current = to;
    }

    /// Draw a curve from the current point to the given point, using the given control point.
    pub fn curve_to(&mut self, to: Point<Pixels>, ctrl: Point<Pixels>) {
        self.contour_count += 1;
        if self.contour_count > 1 {
            self.push_triangle(
                (self.start, self.current, to),
                (point(0., 1.), point(0., 1.), point(0., 1.)),
            );
        }

        self.push_triangle(
            (self.current, ctrl, to),
            (point(0., 0.), point(0.5, 0.), point(1., 1.)),
        );
        self.current = to;
    }

    /// Push a triangle to the Path.
    pub fn push_triangle(
        &mut self,
        xy: (Point<Pixels>, Point<Pixels>, Point<Pixels>),
        st: (Point<f32>, Point<f32>, Point<f32>),
    ) {
        self.bounds = self
            .bounds
            .union(&Bounds {
                origin: xy.0,
                size: Default::default(),
            })
            .union(&Bounds {
                origin: xy.1,
                size: Default::default(),
            })
            .union(&Bounds {
                origin: xy.2,
                size: Default::default(),
            });

        self.vertices.push(PathVertex {
            xy_position: xy.0,
            st_position: st.0,
            content_mask: Default::default(),
        });
        self.vertices.push(PathVertex {
            xy_position: xy.1,
            st_position: st.1,
            content_mask: Default::default(),
        });
        self.vertices.push(PathVertex {
            xy_position: xy.2,
            st_position: st.2,
            content_mask: Default::default(),
        });
    }
}

impl<T> Path<T>
where
    T: Clone + Debug + Default + PartialEq + PartialOrd + Add<T, Output = T> + Sub<Output = T>,
{
    #[allow(unused)]
    #[expect(missing_docs)]
    pub fn clipped_bounds(&self) -> Bounds<T> {
        self.bounds.intersect(&self.content_mask.bounds)
    }
}

impl From<Path<ScaledPixels>> for Primitive {
    fn from(path: Path<ScaledPixels>) -> Self {
        Primitive::Path(path)
    }
}

#[derive(Clone, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct PathVertex<P: Clone + Debug + Default + PartialEq> {
    pub xy_position: Point<P>,
    pub st_position: Point<f32>,
    pub content_mask: ContentMask<P>,
}

#[expect(missing_docs)]
impl PathVertex<Pixels> {
    pub fn scale(&self, factor: f32) -> PathVertex<ScaledPixels> {
        PathVertex {
            xy_position: self.xy_position.scale(factor),
            st_position: self.st_position,
            content_mask: self.content_mask.scale(factor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::size;

    const REST_X: f32 = 100.;

    fn area(x: f32, y: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(4.), ScaledPixels(4.)),
        }
    }

    fn tagged_quad(tag: f32, bounds: Bounds<ScaledPixels>) -> Quad {
        Quad {
            bounds,
            content_mask: ContentMask {
                bounds: Bounds {
                    origin: Point::default(),
                    size: size(ScaledPixels(1000.), ScaledPixels(1000.)),
                },
                ..Default::default()
            },
            border_widths: Edges {
                top: ScaledPixels(tag),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn orbit(radius_x: f32, radius_y: f32) -> ScaledOrbit {
        ScaledOrbit {
            radius: point(ScaledPixels(radius_x), ScaledPixels(radius_y)),
            period: Duration::from_secs(1),
            phase: 0.,
        }
    }

    fn tags(scene: &Scene) -> Vec<f32> {
        scene
            .quads
            .iter()
            .map(|quad| quad.border_widths.top.0)
            .collect()
    }

    fn displaced_tags(scene: &Scene) -> Vec<f32> {
        scene
            .quads
            .iter()
            .filter(|quad| quad.bounds.origin.x.0 != REST_X)
            .map(|quad| quad.border_widths.top.0)
            .collect()
    }

    fn assert_first_quad_origin(scene: &Scene, x: f32, y: f32) {
        let bounds = scene.quads.first().expect("a painted quad").bounds;
        assert!(
            (bounds.origin.x.0 - x).abs() < 0.001 && (bounds.origin.y.0 - y).abs() < 0.001,
            "expected ({x}, {y}), got {:?}",
            bounds.origin
        );
        assert_eq!(bounds.size, size(ScaledPixels(4.), ScaledPixels(4.)));
    }

    #[test]
    fn finish_keeps_orbiting_quads_in_draw_and_insertion_order() {
        let mut scene = Scene::default();
        let shared = area(REST_X, 100.);
        let elsewhere = area(REST_X, 500.);

        scene.insert_primitive(tagged_quad(1., shared));
        scene.insert_orbiting_quad(tagged_quad(2., shared), orbit(10., 0.));
        scene.push_layer(shared);
        scene.insert_primitive(tagged_quad(3., shared));
        scene.insert_orbiting_quad(tagged_quad(4., shared), orbit(10., 0.));
        scene.insert_primitive(tagged_quad(5., shared));
        scene.insert_orbiting_quad(tagged_quad(6., shared), orbit(10., 0.));
        scene.insert_primitive(tagged_quad(7., shared));
        scene.pop_layer();
        scene.insert_primitive(tagged_quad(8., elsewhere));
        scene.insert_orbiting_quad(tagged_quad(9., elsewhere), orbit(10., 0.));
        scene.finish();

        assert_eq!(tags(&scene), [1., 8., 2., 9., 3., 4., 5., 6., 7.]);
        scene.advance_orbits(Duration::ZERO);
        assert_eq!(displaced_tags(&scene), [2., 9., 4., 6.]);
        assert_eq!(tags(&scene), [1., 8., 2., 9., 3., 4., 5., 6., 7.]);
    }

    #[test]
    fn orbiting_quads_are_ordered_by_the_area_they_can_reach() {
        let mut scene = Scene::default();

        scene.insert_primitive(tagged_quad(1., area(110., 100.)));
        scene.insert_orbiting_quad(tagged_quad(2., area(REST_X, 100.)), orbit(10., 0.));
        scene.insert_primitive(tagged_quad(3., area(90., 100.)));
        scene.finish();

        assert_eq!(tags(&scene), [1., 2., 3.]);
        let orders: Vec<_> = scene.quads.iter().map(|quad| quad.order).collect();
        assert!(
            orders.windows(2).all(|pair| pair[0] < pair[1]),
            "{orders:?}"
        );
    }

    #[test]
    fn advance_orbits_moves_quads_along_their_orbit_without_snapping() {
        let mut scene = Scene::default();
        scene.insert_orbiting_quad(tagged_quad(1., area(100.25, 100.5)), orbit(10., 5.));
        scene.finish();

        scene.advance_orbits(Duration::ZERO);
        assert_first_quad_origin(&scene, 110.25, 100.5);
        scene.advance_orbits(Duration::from_millis(125));
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        assert_first_quad_origin(&scene, 100.25 + 10. * diagonal, 100.5 + 5. * diagonal);
        scene.advance_orbits(Duration::from_millis(250));
        assert_first_quad_origin(&scene, 100.25, 105.5);
        scene.advance_orbits(Duration::from_millis(500));
        assert_first_quad_origin(&scene, 90.25, 100.5);
        scene.advance_orbits(Duration::from_millis(3_250));
        assert_first_quad_origin(&scene, 100.25, 105.5);
    }

    #[test]
    fn advance_orbits_applies_the_phase() {
        let mut scene = Scene::default();
        let quarter_turn_ahead = ScaledOrbit {
            phase: std::f32::consts::FRAC_PI_2,
            ..orbit(10., 5.)
        };
        scene.insert_orbiting_quad(tagged_quad(1., area(100., 100.)), quarter_turn_ahead);
        scene.finish();

        scene.advance_orbits(Duration::ZERO);
        assert_first_quad_origin(&scene, 100., 105.);
    }

    #[test]
    fn a_zero_period_leaves_the_quad_at_rest() {
        let mut scene = Scene::default();
        let still = ScaledOrbit {
            period: Duration::ZERO,
            ..orbit(10., 5.)
        };
        scene.insert_orbiting_quad(tagged_quad(1., area(100., 100.)), still);
        scene.finish();

        scene.advance_orbits(Duration::from_millis(250));
        assert_first_quad_origin(&scene, 100., 100.);
        assert!(!scene.has_orbits());
    }

    #[test]
    fn orbiting_quads_are_clipped_by_the_area_they_can_reach() {
        let insert = |bounds, orbit| {
            let mut scene = Scene::default();
            let mut quad = tagged_quad(1., bounds);
            quad.content_mask.bounds.size = size(ScaledPixels(100.), ScaledPixels(100.));
            scene.insert_orbiting_quad(quad, orbit);
            (scene.len(), scene.quads.len(), scene.has_orbits())
        };

        assert_eq!(insert(area(105., 50.), orbit(10., 0.)), (1, 1, true));
        assert_eq!(insert(area(105., 50.), orbit(-10., 0.)), (1, 1, true));
        assert_eq!(insert(area(105., 50.), orbit(2., 0.)), (0, 0, false));
        assert_eq!(insert(area(50., 105.), orbit(10., 0.)), (0, 0, false));
    }

    #[test]
    fn only_orbits_with_nothing_drawn_above_are_handed_over() {
        let mut scene = Scene::default();
        let shared = area(REST_X, 100.);
        let underlined = area(REST_X, 500.);
        let underline = Underline {
            order: 0,
            pad: 0,
            bounds: underlined,
            content_mask: tagged_quad(0., underlined).content_mask,
            color: Hsla::default(),
            thickness: ScaledPixels(1.),
            wavy: false.into(),
        };
        let dot = |tag, bounds| {
            let mut quad = tagged_quad(tag, bounds);
            quad.background = Hsla::default().into();
            quad
        };

        scene.insert_primitive(tagged_quad(1., shared));
        scene.insert_orbiting_quad(dot(2., shared), orbit(10., 0.));
        scene.insert_orbiting_quad(dot(3., shared), orbit(10., 0.));
        scene.push_layer(underlined);
        scene.insert_primitive(underline);
        scene.insert_orbiting_quad(dot(4., underlined), orbit(10., 0.));
        scene.pop_layer();
        scene.finish();

        let mut handed_over = Vec::new();
        scene.hand_over_orbits(2., &mut handed_over);

        assert_eq!(handed_over.len(), 2);
        assert_eq!(
            handed_over.first().map(|orbit| orbit.bounds.origin),
            Some(point(px(REST_X / 2.), px(50.)))
        );
        assert_eq!(tags(&scene), [1., 4.]);
        scene.advance_orbits(Duration::ZERO);
        assert_eq!(displaced_tags(&scene), [4.]);
    }

    #[test]
    fn a_frame_covers_an_orbit_only_under_its_border() {
        let hands_over = |bounds: Bounds<ScaledPixels>, change: fn(&mut Quad)| {
            let mut scene = Scene::default();
            let dot_area = area(REST_X, 100.);
            let mut dot = tagged_quad(1., dot_area);
            dot.background = Hsla::default().into();
            scene.insert_orbiting_quad(dot, orbit(10., 0.));
            let mut frame = tagged_quad(2., bounds);
            frame.background = Hsla::default().opacity(0.).into();
            frame.border_color = Hsla {
                a: 1.,
                ..Hsla::default()
            };
            frame.border_widths = Edges::all(ScaledPixels(2.));
            frame.corner_radii = Corners::all(ScaledPixels(20.));
            change(&mut frame);
            scene.insert_primitive(frame);
            scene.finish();
            let mut handed_over = Vec::new();
            scene.hand_over_orbits(1., &mut handed_over);
            handed_over.len() == 1
        };
        let around = Bounds {
            origin: point(ScaledPixels(20.), ScaledPixels(20.)),
            size: size(ScaledPixels(300.), ScaledPixels(300.)),
        };
        let border_through_the_orbit = Bounds {
            origin: point(ScaledPixels(20.), ScaledPixels(101.)),
            size: size(ScaledPixels(300.), ScaledPixels(300.)),
        };
        let pill = Bounds {
            origin: point(ScaledPixels(70.), ScaledPixels(74.)),
            size: size(ScaledPixels(200.), ScaledPixels(56.)),
        };

        assert!(hands_over(around, |_| {}));
        assert!(hands_over(pill, |frame| {
            frame.corner_radii = Corners::all(ScaledPixels(28.))
        }));
        assert!(!hands_over(pill, |frame| {
            frame.bounds.origin.x = ScaledPixels(87.);
            frame.corner_radii = Corners::all(ScaledPixels(28.));
        }));
        assert!(!hands_over(border_through_the_orbit, |_| {}));
        assert!(hands_over(border_through_the_orbit, |frame| {
            frame.border_color = Hsla::default().opacity(0.)
        }));
        assert!(!hands_over(around, |frame| {
            frame.background = Hsla {
                a: 1.,
                ..Hsla::default()
            }
            .into()
        }));
    }

    #[test]
    fn replay_keeps_the_orbit() {
        let mut previous = Scene::default();
        previous.insert_orbiting_quad(tagged_quad(1., area(100., 100.)), orbit(10., 5.));
        previous.finish();
        previous.advance_orbits(Duration::ZERO);

        let mut scene = Scene::default();
        scene.replay(0..previous.len(), &previous);
        scene.finish();
        assert!(scene.has_orbits());
        assert_eq!(scene.len(), previous.len());
        assert_first_quad_origin(&scene, 100., 100.);

        scene.advance_orbits(Duration::from_millis(250));
        assert_first_quad_origin(&scene, 100., 105.);

        scene.clear();
        assert!(!scene.has_orbits());
        assert!(scene.is_empty());
    }
}
