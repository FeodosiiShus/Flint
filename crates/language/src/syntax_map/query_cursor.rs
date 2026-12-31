use std::{
    fmt,
    ops::{Deref, DerefMut, Range},
};

use text::{Anchor, OffsetRangeExt, Point, ToPoint};
use tree_sitter::QueryCursor;

use crate::QUERY_CURSORS;

use super::ChangeRegionSet;

pub(crate) struct QueryCursorHandle(QueryCursor);

impl QueryCursorHandle {
    pub fn new() -> Self {
        let mut cursor = QUERY_CURSORS.lock().pop().unwrap_or_default();
        cursor.set_match_limit(64);
        QueryCursorHandle(cursor)
    }
}

impl Deref for QueryCursorHandle {
    type Target = QueryCursor;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for QueryCursorHandle {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for QueryCursorHandle {
    fn drop(&mut self) {
        self.0.set_byte_range(0..usize::MAX);
        self.0
            .set_point_range(Point::zero().to_ts_point()..Point::MAX.to_ts_point());
        self.0.set_containing_byte_range(0..usize::MAX);
        self.0.set_max_start_depth(None);
        self.0
            .set_containing_point_range(Point::zero().to_ts_point()..Point::MAX.to_ts_point());
        QUERY_CURSORS
            .lock()
            .push(std::mem::replace(&mut self.0, QueryCursor::new()))
    }
}

pub trait ToTreeSitterPoint {
    fn to_ts_point(self) -> tree_sitter::Point;
    fn from_ts_point(point: tree_sitter::Point) -> Self;
}

impl ToTreeSitterPoint for Point {
    fn to_ts_point(self) -> tree_sitter::Point {
        tree_sitter::Point::new(self.row as usize, self.column as usize)
    }

    fn from_ts_point(point: tree_sitter::Point) -> Self {
        Point::new(point.row as u32, point.column as u32)
    }
}

pub(crate) struct LogIncludedRanges<'a>(pub(super) &'a [tree_sitter::Range]);
struct LogPoint(Point);
pub(crate) struct LogAnchorRange<'a>(
    pub(super) &'a Range<Anchor>,
    pub(super) &'a text::BufferSnapshot,
);
pub(crate) struct LogOffsetRanges<'a>(
    pub(super) &'a [Range<usize>],
    pub(super) &'a text::BufferSnapshot,
);
pub(crate) struct LogChangedRegions<'a>(
    pub(super) &'a ChangeRegionSet,
    pub(super) &'a text::BufferSnapshot,
);

impl fmt::Debug for LogIncludedRanges<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|range| {
                let start = range.start_point;
                let end = range.end_point;
                (start.row, start.column)..(end.row, end.column)
            }))
            .finish()
    }
}

impl fmt::Debug for LogAnchorRange<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let range = self.0.to_point(self.1);
        (LogPoint(range.start)..LogPoint(range.end)).fmt(f)
    }
}

impl fmt::Debug for LogOffsetRanges<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|range| {
                LogPoint(range.start.to_point(self.1))..LogPoint(range.end.to_point(self.1))
            }))
            .finish()
    }
}

impl fmt::Debug for LogChangedRegions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(
                self.0
                    .0
                    .iter()
                    .map(|region| LogAnchorRange(&region.range, self.1)),
            )
            .finish()
    }
}

impl fmt::Debug for LogPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (self.0.row, self.0.column).fmt(f)
    }
}
