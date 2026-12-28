use std::{cell::Cell, rc::Rc};

use gpui::{Bounds, ClickEvent, DragMoveEvent, EntityId, Hsla, Point, canvas};
use ui::{ResizeHandle, prelude::*};

use crate::git_log::properties::LogAppProperties;

pub(super) const DIVIDER_WIDTH: Pixels = px(1.);
const RESET_PROPORTION: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SplitterKind {
    Branches,
    Changes,
    Details,
}

impl SplitterKind {
    fn is_vertical(self) -> bool {
        matches!(self, SplitterKind::Details)
    }

    fn fixes_first_pane(self) -> bool {
        matches!(self, SplitterKind::Branches)
    }

    fn handle_id(self) -> &'static str {
        match self {
            SplitterKind::Branches => "git-log-branches-splitter",
            SplitterKind::Changes => "git-log-changes-splitter",
            SplitterKind::Details => "git-log-details-splitter",
        }
    }

    fn handle_zone_id(self) -> &'static str {
        match self {
            SplitterKind::Branches => "git-log-branches-splitter-zone",
            SplitterKind::Changes => "git-log-changes-splitter-zone",
            SplitterKind::Details => "git-log-details-splitter-zone",
        }
    }

    pub(super) fn size(self, properties: &LogAppProperties) -> SplitterSize {
        match self {
            SplitterKind::Branches => SplitterSize::Pixels(px(properties.branches_splitter_width)),
            SplitterKind::Changes => SplitterSize::Pixels(px(properties.changes_splitter_width)),
            SplitterKind::Details => {
                SplitterSize::Proportion(properties.details_splitter_proportion)
            }
        }
    }

    pub(super) fn with_size(
        self,
        properties: &LogAppProperties,
        size: SplitterSize,
    ) -> LogAppProperties {
        let mut properties = properties.clone();
        match (self, size) {
            (SplitterKind::Branches, SplitterSize::Pixels(width)) => {
                properties.branches_splitter_width = f32::from(width);
            }
            (SplitterKind::Changes, SplitterSize::Pixels(width)) => {
                properties.changes_splitter_width = f32::from(width);
            }
            (SplitterKind::Details, SplitterSize::Proportion(proportion)) => {
                properties.details_splitter_proportion = proportion;
            }
            _ => {}
        }
        properties
    }

    pub(super) fn reset_size(self, bounds: Option<Bounds<Pixels>>) -> SplitterSize {
        match self {
            SplitterKind::Details => SplitterSize::Proportion(RESET_PROPORTION),
            _ => {
                let extent = bounds.map_or(Pixels::ZERO, |bounds| bounds.size.width);
                SplitterSize::Pixels(((extent - DIVIDER_WIDTH).max(Pixels::ZERO)) * 0.5)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SplitterSize {
    Proportion(f32),
    Pixels(Pixels),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DraggedLogSplitter {
    pub(super) tab: EntityId,
    pub(super) kind: SplitterKind,
}

pub(super) type BoundsCell = Rc<Cell<Option<Bounds<Pixels>>>>;

#[derive(Clone, Default)]
pub(super) struct SplitterBounds {
    branches: BoundsCell,
    changes: BoundsCell,
    details: BoundsCell,
}

impl SplitterBounds {
    pub(super) fn cell(&self, kind: SplitterKind) -> BoundsCell {
        match kind {
            SplitterKind::Branches => self.branches.clone(),
            SplitterKind::Changes => self.changes.clone(),
            SplitterKind::Details => self.details.clone(),
        }
    }

    pub(super) fn get(&self, kind: SplitterKind) -> Option<Bounds<Pixels>> {
        self.cell(kind).get()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Splitter {
    pub(super) kind: SplitterKind,
    pub(super) size: SplitterSize,
    pub(super) first_minimum: Pixels,
    pub(super) second_minimum: Pixels,
}

impl Splitter {
    pub(super) fn dragged_size(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> SplitterSize {
        match self.size {
            SplitterSize::Proportion(_) => {
                let (offset, extent) = if self.kind.is_vertical() {
                    (position.y - bounds.top(), bounds.size.height)
                } else {
                    (position.x - bounds.left(), bounds.size.width)
                };
                let thickness = extent.as_f32();
                let total = thickness - DIVIDER_WIDTH.as_f32();
                let first_minimum = self.first_minimum.as_f32();
                let second_minimum = self.second_minimum.as_f32();
                SplitterSize::Proportion(dragged_proportion(
                    offset.as_f32(),
                    thickness,
                    minimum_proportion(first_minimum, second_minimum, total),
                    minimum_proportion(second_minimum, first_minimum, total),
                ))
            }
            SplitterSize::Pixels(_) => {
                let total = (bounds.size.width - DIVIDER_WIDTH).max(Pixels::ZERO);
                let first = self.clamped_first_width(position.x - bounds.left(), total);
                let width = if self.kind.fixes_first_pane() {
                    first
                } else {
                    total - first
                };
                SplitterSize::Pixels(width)
            }
        }
    }

    fn clamped_first_width(&self, offset: Pixels, total: Pixels) -> Pixels {
        let offset = offset.max(Pixels::ZERO).min(total);
        if self.first_minimum + self.second_minimum <= total {
            offset
                .max(self.first_minimum)
                .min(total - self.second_minimum)
        } else {
            offset
        }
    }

    pub(super) fn render(
        self,
        tab: EntityId,
        first: AnyElement,
        second: AnyElement,
        divider_color: Hsla,
        bounds_cell: BoundsCell,
        on_divider_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        on_drag_move: impl Fn(&DragMoveEvent<DraggedLogSplitter>, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let vertical = self.kind.is_vertical();
        let first_pane = match self.size {
            SplitterSize::Proportion(proportion) => div()
                .flex_basis(Pixels::ZERO)
                .flex_grow(proportion)
                .flex_shrink_1(),
            SplitterSize::Pixels(width) if self.kind.fixes_first_pane() => {
                div().flex_basis(width).flex_shrink_1()
            }
            SplitterSize::Pixels(_) => div().flex_1(),
        }
        .overflow_hidden()
        .map(|pane| {
            if vertical {
                pane.w_full().min_h(self.first_minimum)
            } else {
                pane.h_full().min_w(self.first_minimum)
            }
        })
        .child(first);
        let half_overlap = px((ResizeHandle::GRAB_WIDTH.as_f32() - DIVIDER_WIDTH.as_f32()) / 2.);
        let resize_handle = if vertical {
            ResizeHandle::between_rows(self.kind.handle_id())
        } else {
            ResizeHandle::between_columns(self.kind.handle_id())
        }
        .on_click(on_divider_click)
        .on_drag(
            DraggedLogSplitter {
                tab,
                kind: self.kind,
            },
            |_, _, _, cx| cx.new(|_| gpui::Empty),
        );
        let zone_id = self.kind.handle_zone_id();
        let handle = div()
            .absolute()
            .map(|handle| {
                if vertical {
                    handle
                        .left_0()
                        .w_full()
                        .top(-half_overlap)
                        .h(ResizeHandle::GRAB_WIDTH)
                } else {
                    handle
                        .top_0()
                        .h_full()
                        .left(-half_overlap)
                        .w(ResizeHandle::GRAB_WIDTH)
                }
            })
            .debug_selector(move || zone_id.into())
            .child(resize_handle);
        let divider = div()
            .relative()
            .flex_none()
            .bg(divider_color)
            .map(|divider| {
                if vertical {
                    divider.w_full().h(DIVIDER_WIDTH)
                } else {
                    divider.h_full().w(DIVIDER_WIDTH)
                }
            })
            .child(handle);
        let second_pane = match self.size {
            SplitterSize::Proportion(proportion) => div()
                .flex_basis(Pixels::ZERO)
                .flex_grow(1. - proportion)
                .flex_shrink_1(),
            SplitterSize::Pixels(width) if !self.kind.fixes_first_pane() => {
                div().flex_basis(width).flex_shrink_1()
            }
            SplitterSize::Pixels(_) => div().flex_1(),
        }
        .overflow_hidden()
        .map(|pane| {
            if vertical {
                pane.w_full().min_h(self.second_minimum)
            } else {
                pane.h_full().min_w(self.second_minimum)
            }
        })
        .child(second);
        let bounds_tracker = canvas(
            move |bounds, _, _| bounds_cell.set(Some(bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .relative()
            .flex()
            .size_full()
            .map(|split| {
                if vertical {
                    split.flex_col()
                } else {
                    split.flex_row()
                }
            })
            .on_drag_move(on_drag_move)
            .child(first_pane)
            .child(divider)
            .child(second_pane)
            .child(bounds_tracker)
            .into_any_element()
    }
}

fn minimum_proportion(minimum: f32, other_minimum: f32, total: f32) -> f32 {
    if total <= 0. || total < minimum + other_minimum {
        0.
    } else {
        minimum / total
    }
}

fn dragged_proportion(
    position: f32,
    thickness: f32,
    first_minimum_proportion: f32,
    second_minimum_proportion: f32,
) -> f32 {
    let thickness = if thickness <= 0. { 1. } else { thickness };
    (position / thickness)
        .max(first_minimum_proportion)
        .min(1. - second_minimum_proportion)
        .clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    fn splitter(kind: SplitterKind, size: SplitterSize) -> Splitter {
        Splitter {
            kind,
            size,
            first_minimum: Pixels::ZERO,
            second_minimum: Pixels::ZERO,
        }
    }

    fn bounds(width: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(100.), px(50.)),
            size: size(px(width), px(height)),
        }
    }

    #[test]
    fn dragging_branches_resizes_the_leading_pane_to_the_mouse() {
        let splitter = splitter(SplitterKind::Branches, SplitterSize::Pixels(px(248.)));
        let size = splitter.dragged_size(point(px(100. + 300.), px(60.)), bounds(1000., 400.));
        assert_eq!(size, SplitterSize::Pixels(px(300.)));
    }

    #[test]
    fn dragging_changes_resizes_the_trailing_pane_to_the_mouse() {
        let splitter = splitter(SplitterKind::Changes, SplitterSize::Pixels(px(300.)));
        let size = splitter.dragged_size(point(px(100. + 600.), px(60.)), bounds(1000., 400.));
        assert_eq!(size, SplitterSize::Pixels(px(399.)));
    }

    #[test]
    fn dragging_pixel_splitters_honours_both_minimum_sizes_like_one_pixel_divider() {
        let mut splitter = splitter(SplitterKind::Branches, SplitterSize::Pixels(px(248.)));
        splitter.first_minimum = px(100.);
        splitter.second_minimum = px(60.);
        let frame = bounds(1001., 400.);
        assert_eq!(
            splitter.dragged_size(point(px(110.), px(60.)), frame),
            SplitterSize::Pixels(px(100.))
        );
        assert_eq!(
            splitter.dragged_size(point(px(100. + 995.), px(60.)), frame),
            SplitterSize::Pixels(px(940.))
        );
    }

    #[test]
    fn pixel_minimum_sizes_stop_applying_when_the_splitter_is_too_small_for_both() {
        let mut splitter = splitter(SplitterKind::Branches, SplitterSize::Pixels(px(248.)));
        splitter.first_minimum = px(100.);
        splitter.second_minimum = px(60.);
        let frame = bounds(121., 400.);
        assert_eq!(
            splitter.dragged_size(point(px(100.), px(60.)), frame),
            SplitterSize::Pixels(Pixels::ZERO)
        );
        assert_eq!(
            splitter.dragged_size(point(px(100. + 120.), px(60.)), frame),
            SplitterSize::Pixels(px(120.))
        );
    }

    #[test]
    fn dragging_details_follows_the_mouse_along_the_height() {
        let splitter = splitter(SplitterKind::Details, SplitterSize::Proportion(0.7));
        let size = splitter.dragged_size(point(px(900.), px(50. + 300.)), bounds(1000., 400.));
        assert_eq!(size, SplitterSize::Proportion(0.75));
    }

    #[test]
    fn details_minimum_sizes_stop_applying_when_the_splitter_is_too_small_for_both() {
        let mut splitter = splitter(SplitterKind::Details, SplitterSize::Proportion(0.7));
        splitter.first_minimum = px(100.);
        splitter.second_minimum = px(60.);
        let frame = bounds(1000., 121.);
        let near_start = splitter.dragged_size(point(px(100.), px(50.)), frame);
        assert_eq!(near_start, SplitterSize::Proportion(0.));
        let near_end = splitter.dragged_size(point(px(100.), px(50. + 121.)), frame);
        assert_eq!(near_end, SplitterSize::Proportion(1.));
    }

    #[test]
    fn sizes_are_read_and_replaced_per_splitter() {
        let properties = LogAppProperties::default();
        assert_eq!(
            SplitterKind::Branches.size(&properties),
            SplitterSize::Pixels(px(248.))
        );
        assert_eq!(
            SplitterKind::Changes.size(&properties),
            SplitterSize::Pixels(px(300.))
        );
        let updated = SplitterKind::Details.with_size(&properties, SplitterSize::Proportion(0.4));
        assert_eq!(
            SplitterKind::Details.size(&updated),
            SplitterSize::Proportion(0.4)
        );
        assert_eq!(
            SplitterKind::Branches.size(&updated),
            SplitterKind::Branches.size(&properties)
        );
        let resized = SplitterKind::Changes.with_size(&updated, SplitterSize::Pixels(px(320.)));
        assert_eq!(
            SplitterKind::Changes.size(&resized),
            SplitterSize::Pixels(px(320.))
        );
    }

    #[test]
    fn resetting_centres_the_splitter() {
        assert_eq!(
            SplitterKind::Branches.reset_size(Some(bounds(1001., 400.))),
            SplitterSize::Pixels(px(500.))
        );
        assert_eq!(
            SplitterKind::Changes.reset_size(Some(bounds(1001., 400.))),
            SplitterSize::Pixels(px(500.))
        );
        assert_eq!(
            SplitterKind::Details.reset_size(None),
            SplitterSize::Proportion(0.5)
        );
    }
}
