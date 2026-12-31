use crate::{Diagnostic, RelatedInformation, RelatedLocation, range_to_lsp};
use anyhow::Result;
use collections::HashMap;
use lsp::LanguageServerId;
use serde::Serialize;
use std::{
    cmp::{Ordering, Reverse},
    iter,
    ops::Range,
    sync::Arc,
};
use sum_tree::{self, Bias, SumTree};
use text::{Anchor, FromAnchor, PointUtf16, ToOffset};

/// A set of diagnostics associated with a given buffer, provided
/// by a single language server.
///
/// The diagnostics are stored in a [`SumTree`], which allows this struct
/// to be cheaply copied, and allows for efficient retrieval of the
/// diagnostics that intersect a given range of the buffer.
#[derive(Clone, Debug)]
pub struct DiagnosticSet {
    diagnostics: SumTree<DiagnosticEntry<Anchor>>,
}

/// A single diagnostic in a set. Generic over its range type, because
/// the diagnostics are stored internally as [`Anchor`]s, but can be
/// resolved to different coordinates types like [`usize`] byte offsets or
/// [`Point`](gpui::Point)s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiagnosticEntry<T> {
    /// The range of the buffer where the diagnostic applies.
    pub range: Range<T>,
    /// The information about the diagnostic.
    pub diagnostic: Diagnostic,
    /// The related information the language server attached to the diagnostic. Its
    /// locations are in the same coordinates as `range`, so that they are converted
    /// and followed the same way.
    pub related_information: Option<Arc<[RelatedInformation<T>]>>,
}

impl<T> DiagnosticEntry<T> {
    pub fn new(range: Range<T>, diagnostic: Diagnostic) -> Self {
        Self {
            range,
            diagnostic,
            related_information: None,
        }
    }
}

impl<T: Clone> DiagnosticEntry<T> {
    /// Converts the entry to a different buffer coordinate type, taking the related
    /// information with it so that its locations stay in the same space as the range.
    pub fn map_coordinates<O>(
        self,
        mut map: impl FnMut(&Range<T>) -> Range<O>,
    ) -> DiagnosticEntry<O> {
        DiagnosticEntry {
            range: map(&self.range),
            related_information: self.related_information.as_ref().map(|information| {
                information
                    .iter()
                    .map(|information| information.map_location(&mut map))
                    .collect()
            }),
            diagnostic: self.diagnostic,
        }
    }
}

/// A single diagnostic in a set. Generic over its range type, because
/// the diagnostics are stored internally as [`Anchor`]s, but can be
/// resolved to different coordinates types like [`usize`] byte offsets or
/// [`Point`](gpui::Point)s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiagnosticEntryRef<'a, T> {
    /// The range of the buffer where the diagnostic applies.
    pub range: Range<T>,
    /// The information about the diagnostic.
    pub diagnostic: &'a Diagnostic,
}

impl<T: PartialEq> PartialEq<DiagnosticEntry<T>> for DiagnosticEntryRef<'_, T> {
    fn eq(&self, other: &DiagnosticEntry<T>) -> bool {
        self.range == other.range && *self.diagnostic == other.diagnostic
    }
}

impl<T: PartialEq> PartialEq<DiagnosticEntryRef<'_, T>> for DiagnosticEntry<T> {
    fn eq(&self, other: &DiagnosticEntryRef<'_, T>) -> bool {
        self.range == other.range && self.diagnostic == *other.diagnostic
    }
}

impl<T: Clone> DiagnosticEntryRef<'_, T> {
    /// The related information is not part of a reference, so the entry is returned
    /// without it.
    pub fn to_owned(&self) -> DiagnosticEntry<T> {
        DiagnosticEntry::new(self.range.clone(), self.diagnostic.clone())
    }
}

impl<'a> DiagnosticEntryRef<'a, Anchor> {
    /// Converts the [DiagnosticEntry] to a different buffer coordinate type.
    pub fn resolve<O: FromAnchor>(
        &self,
        buffer: &text::BufferSnapshot,
    ) -> DiagnosticEntryRef<'a, O> {
        DiagnosticEntryRef {
            range: O::from_anchor(&self.range.start, buffer)
                ..O::from_anchor(&self.range.end, buffer),
            diagnostic: &self.diagnostic,
        }
    }
}

/// A group of related diagnostics, ordered by their start position
/// in the buffer.
#[derive(Debug, Serialize)]
pub struct DiagnosticGroup<'a, T> {
    /// The diagnostics.
    pub entries: Vec<DiagnosticEntryRef<'a, T>>,
    /// The index into `entries` where the primary diagnostic is stored.
    pub primary_ix: usize,
}

impl<'a> DiagnosticGroup<'a, Anchor> {
    /// Converts the entries in this [`DiagnosticGroup`] to a different buffer coordinate type.
    pub fn resolve<O: FromAnchor>(&self, buffer: &text::BufferSnapshot) -> DiagnosticGroup<'a, O> {
        DiagnosticGroup {
            entries: self
                .entries
                .iter()
                .map(|entry| entry.resolve(buffer))
                .collect(),
            primary_ix: self.primary_ix,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Summary {
    start: Anchor,
    end: Anchor,
    min_start: Anchor,
    max_end: Anchor,
    count: usize,
}

impl DiagnosticEntry<PointUtf16> {
    /// Returns a raw LSP diagnostic used to provide diagnostic context to LSP
    /// codeAction request. `uri` names the file this entry belongs to, which the
    /// related information of that same file is reported against.
    pub fn to_lsp_diagnostic_stub(&self, uri: &lsp::Uri) -> Result<lsp::Diagnostic> {
        let range = range_to_lsp(self.range.clone())?;

        let mut related_information = None;
        if let Some(information) = &self.related_information {
            let mut locations = Vec::with_capacity(information.len());
            for information in information.iter() {
                locations.push(lsp::DiagnosticRelatedInformation {
                    location: match &information.location {
                        RelatedLocation::InBuffer(range) => lsp::Location {
                            uri: uri.clone(),
                            range: range_to_lsp(range.clone())?,
                        },
                        RelatedLocation::InAnotherFile(location) => location.clone(),
                    },
                    message: information.message.clone(),
                });
            }
            related_information = Some(locations);
        }

        Ok(lsp::Diagnostic {
            range,
            code: self.diagnostic.code.clone(),
            severity: Some(self.diagnostic.severity),
            source: self.diagnostic.source.clone(),
            message: self.diagnostic.message.to_lsp_message(),
            data: self.diagnostic.data.clone(),
            related_information,
            ..Default::default()
        })
    }
}

impl DiagnosticSet {
    /// Constructs a [DiagnosticSet] from a sequence of entries, ordered by
    /// their position in the buffer.
    pub fn from_sorted_entries<I>(iter: I, buffer: &text::BufferSnapshot) -> Self
    where
        I: IntoIterator<Item = DiagnosticEntry<Anchor>>,
    {
        Self {
            diagnostics: SumTree::from_iter(iter, buffer),
        }
    }

    /// Constructs a [DiagnosticSet] from a sequence of entries in an arbitrary order.
    pub fn new<I>(iter: I, buffer: &text::BufferSnapshot) -> Self
    where
        I: IntoIterator<Item = DiagnosticEntry<PointUtf16>>,
    {
        let mut entries = iter.into_iter().collect::<Vec<_>>();
        entries.sort_unstable_by_key(|entry| (entry.range.start, Reverse(entry.range.end)));
        Self {
            diagnostics: SumTree::from_iter(
                entries.into_iter().map(|entry| {
                    entry.map_coordinates(|range| {
                        buffer.anchor_before(range.start)..buffer.anchor_before(range.end)
                    })
                }),
                buffer,
            ),
        }
    }

    /// Returns the number of diagnostics in the set.
    pub fn len(&self) -> usize {
        self.diagnostics.summary().count
    }
    /// Returns true when there are no diagnostics in this diagnostic set
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns an iterator over the diagnostic entries in the set.
    pub fn iter(&self) -> impl Iterator<Item = &DiagnosticEntry<Anchor>> {
        self.diagnostics.iter()
    }

    /// Returns an iterator over the diagnostic entries that intersect the
    /// given range of the buffer.
    pub fn range<'a, T, O>(
        &'a self,
        range: Range<T>,
        buffer: &'a text::BufferSnapshot,
        inclusive: bool,
        reversed: bool,
    ) -> impl 'a + Iterator<Item = DiagnosticEntryRef<'a, O>>
    where
        T: 'a + ToOffset,
        O: FromAnchor,
    {
        self.entries_in_range(range, buffer, inclusive, reversed)
            .map(|entry| entry.resolve(buffer))
    }

    /// Returns an iterator over the stored entries that intersect the given range of
    /// the buffer, with their ranges left in the buffer's own coordinates.
    pub fn entries_in_range<'a, T>(
        &'a self,
        range: Range<T>,
        buffer: &'a text::BufferSnapshot,
        inclusive: bool,
        reversed: bool,
    ) -> impl 'a + Iterator<Item = &'a DiagnosticEntry<Anchor>>
    where
        T: 'a + ToOffset,
    {
        let end_bias = if inclusive { Bias::Right } else { Bias::Left };
        let range = buffer.anchor_before(range.start)..buffer.anchor_at(range.end, end_bias);
        let mut cursor = self.diagnostics.filter::<_, ()>(buffer, {
            move |summary: &Summary| {
                let start_cmp = range.start.cmp(&summary.max_end, buffer);
                let end_cmp = range.end.cmp(&summary.min_start, buffer);
                if inclusive {
                    start_cmp <= Ordering::Equal && end_cmp >= Ordering::Equal
                } else {
                    start_cmp == Ordering::Less && end_cmp == Ordering::Greater
                }
            }
        });

        if reversed {
            cursor.prev();
        } else {
            cursor.next();
        }
        iter::from_fn({
            move || {
                let entry = cursor.item()?;
                if reversed {
                    cursor.prev();
                } else {
                    cursor.next();
                }
                Some(entry)
            }
        })
    }

    /// Adds all of this set's diagnostic groups to the given output vector.
    pub fn groups<'a>(
        &'a self,
        language_server_id: LanguageServerId,
        output: &mut Vec<(LanguageServerId, DiagnosticGroup<'a, Anchor>)>,
        buffer: &text::BufferSnapshot,
    ) {
        let mut groups = HashMap::default();
        for entry in self.diagnostics.iter() {
            groups
                .entry(entry.diagnostic.group_id)
                .or_insert(Vec::new())
                .push(DiagnosticEntryRef {
                    range: entry.range.clone(),
                    diagnostic: &entry.diagnostic,
                });
        }

        let start_ix = output.len();
        output.extend(groups.into_values().filter_map(|mut entries| {
            entries.sort_unstable_by(|a, b| a.range.start.cmp(&b.range.start, buffer));
            entries
                .iter()
                .position(|entry| entry.diagnostic.is_primary)
                .map(|primary_ix| {
                    (
                        language_server_id,
                        DiagnosticGroup {
                            entries,
                            primary_ix,
                        },
                    )
                })
        }));
        if let Some(tail) = output.get_mut(start_ix..) {
            tail.sort_unstable_by(|(id_a, group_a), (id_b, group_b)| {
                let a_start = group_a
                    .entries
                    .get(group_a.primary_ix)
                    .map(|e| &e.range.start);
                let b_start = group_b
                    .entries
                    .get(group_b.primary_ix)
                    .map(|e| &e.range.start);
                match (a_start, b_start) {
                    (Some(a_start), Some(b_start)) => {
                        a_start.cmp(b_start, buffer).then_with(|| id_a.cmp(id_b))
                    }
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => id_a.cmp(id_b),
                }
            });
        }
    }

    /// Returns all of the diagnostics in a particular diagnostic group,
    /// in order of their position in the buffer.
    pub fn group<'a, O: FromAnchor>(
        &'a self,
        group_id: usize,
        buffer: &'a text::BufferSnapshot,
    ) -> impl 'a + Iterator<Item = DiagnosticEntryRef<'a, O>> {
        self.iter()
            .filter(move |entry| entry.diagnostic.group_id == group_id)
            .map(|entry| entry.resolve(buffer))
    }
}

impl sum_tree::Item for DiagnosticEntry<Anchor> {
    type Summary = Summary;

    fn summary(&self, _cx: &text::BufferSnapshot) -> Self::Summary {
        Summary {
            start: self.range.start,
            end: self.range.end,
            min_start: self.range.start,
            max_end: self.range.end,
            count: 1,
        }
    }
}

impl DiagnosticEntry<Anchor> {
    /// Converts the [DiagnosticEntry] to a different buffer coordinate type.
    pub fn resolve<'a, O: FromAnchor>(
        &'a self,
        buffer: &text::BufferSnapshot,
    ) -> DiagnosticEntryRef<'a, O> {
        DiagnosticEntryRef {
            range: O::from_anchor(&self.range.start, buffer)
                ..O::from_anchor(&self.range.end, buffer),
            diagnostic: &self.diagnostic,
        }
    }
}

impl sum_tree::Summary for Summary {
    type Context<'a> = &'a text::BufferSnapshot;

    fn zero(buffer: &text::BufferSnapshot) -> Self {
        Self {
            start: Anchor::min_for_buffer(buffer.remote_id()),
            end: Anchor::max_for_buffer(buffer.remote_id()),
            min_start: Anchor::max_for_buffer(buffer.remote_id()),
            max_end: Anchor::min_for_buffer(buffer.remote_id()),
            count: 0,
        }
    }

    fn add_summary(&mut self, other: &Self, buffer: Self::Context<'_>) {
        if other.min_start.cmp(&self.min_start, buffer).is_lt() {
            self.min_start = other.min_start;
        }
        if other.max_end.cmp(&self.max_end, buffer).is_gt() {
            self.max_end = other.max_end;
        }
        self.start = other.start;
        self.end = other.end;
        self.count += other.count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Buffer, DiagnosticMessage};
    use gpui::{AppContext as _, TestAppContext};

    fn diagnostic(message: &str, group_id: usize, is_primary: bool) -> Diagnostic {
        Diagnostic {
            message: DiagnosticMessage::plain(message),
            group_id,
            is_primary,
            ..Default::default()
        }
    }

    fn entry<M: Into<DiagnosticMessage>>(
        range: Range<PointUtf16>,
        message: M,
    ) -> DiagnosticEntry<PointUtf16> {
        DiagnosticEntry::new(
            range,
            Diagnostic {
                message: message.into(),
                ..Default::default()
            },
        )
    }

    fn range(row: u32, start: u32, end_row: u32, end: u32) -> Range<PointUtf16> {
        PointUtf16::new(row, start)..PointUtf16::new(end_row, end)
    }

    #[gpui::test]
    fn new_sorts_entries_by_start_then_end(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                entry(range(1, 0, 1, 3), "second"),
                entry(range(0, 0, 0, 1), "short"),
                entry(range(0, 0, 0, 3), "long"),
                entry(range(2, 0, 2, 5), "third"),
            ],
            &snapshot,
        );
        let messages: Vec<_> = set
            .iter()
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(messages, vec!["long", "short", "second", "third"]);
    }

    #[gpui::test]
    fn empty_set_has_zero_len_and_is_empty(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("text", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(Vec::<DiagnosticEntry<PointUtf16>>::new(), &snapshot);
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        assert_eq!(set.iter().count(), 0);
    }

    #[gpui::test]
    fn len_reports_number_of_entries(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![entry(range(0, 0, 0, 2), "a"), entry(range(1, 0, 1, 2), "b")],
            &snapshot,
        );
        assert_eq!(set.len(), 2);
        assert!(!set.is_empty());
    }

    #[gpui::test]
    fn from_sorted_entries_preserves_order_and_anchors(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("alpha\nbeta", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let first = DiagnosticEntry::new(
            snapshot.anchor_before(0)..snapshot.anchor_before(2),
            diagnostic("first", 0, true),
        );
        let second = DiagnosticEntry::new(
            snapshot.anchor_before(6)..snapshot.anchor_before(8),
            diagnostic("second", 1, true),
        );
        let set = DiagnosticSet::from_sorted_entries(vec![first, second], &snapshot);
        let messages: Vec<_> = set
            .iter()
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(messages, vec!["first", "second"]);
    }

    #[gpui::test]
    fn entries_in_range_returns_intersecting_entries(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                entry(range(0, 0, 0, 3), "one"),
                entry(range(1, 0, 1, 3), "two"),
                entry(range(2, 0, 2, 5), "three"),
            ],
            &snapshot,
        );
        let in_first = set
            .entries_in_range::<usize>(1..3, &snapshot, true, false)
            .count();
        assert_eq!(in_first, 1);
        let in_middle = set
            .entries_in_range::<usize>(4..7, &snapshot, true, false)
            .count();
        assert_eq!(in_middle, 1);
        let spanning = set
            .entries_in_range::<usize>(2..9, &snapshot, true, false)
            .count();
        assert_eq!(spanning, 3);
    }

    #[gpui::test]
    fn entries_in_range_inclusive_includes_touching_entries(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                entry(range(0, 0, 0, 3), "one"),
                entry(range(1, 0, 1, 3), "two"),
            ],
            &snapshot,
        );
        assert_eq!(
            set.entries_in_range::<usize>(3..4, &snapshot, true, false)
                .count(),
            2
        );
        assert_eq!(
            set.entries_in_range::<usize>(3..4, &snapshot, false, false)
                .count(),
            0
        );
    }

    #[gpui::test]
    fn entries_in_range_can_be_reversed(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                entry(range(0, 0, 0, 3), "one"),
                entry(range(1, 0, 1, 3), "two"),
                entry(range(2, 0, 2, 5), "three"),
            ],
            &snapshot,
        );
        let forward: Vec<_> = set
            .entries_in_range::<usize>(0..13, &snapshot, true, false)
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        let backward: Vec<_> = set
            .entries_in_range::<usize>(0..13, &snapshot, true, false)
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(forward, vec!["one", "two", "three"]);
        let reversed: Vec<_> = set
            .entries_in_range::<usize>(0..13, &snapshot, true, true)
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(reversed, vec!["three", "two", "one"]);
        let _ = backward;
    }

    #[gpui::test]
    fn range_resolves_entries_to_requested_coordinates(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                entry(range(0, 0, 0, 3), "one"),
                entry(range(1, 0, 1, 3), "two"),
            ],
            &snapshot,
        );
        let ranges: Vec<_> = set
            .range::<usize, usize>(0..8, &snapshot, true, false)
            .map(|entry| (entry.range.clone(), entry.diagnostic.message.as_str()))
            .collect();
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].0, 0..3);
        assert_eq!(ranges[1].0, 4..7);
    }

    #[gpui::test]
    fn group_returns_only_entries_of_the_requested_group(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let set = DiagnosticSet::new(
            vec![
                DiagnosticEntry::new(range(0, 0, 0, 1), diagnostic("g1-a", 1, false)),
                DiagnosticEntry::new(range(1, 0, 1, 1), diagnostic("g2-a", 2, true)),
                DiagnosticEntry::new(range(2, 0, 2, 1), diagnostic("g1-b", 1, false)),
            ],
            &snapshot,
        );
        let group1: Vec<_> = set
            .group::<usize>(1, &snapshot)
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(group1, vec!["g1-a", "g1-b"]);
        let group2: Vec<_> = set
            .group::<usize>(2, &snapshot)
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(group2, vec!["g2-a"]);
    }

    #[gpui::test]
    fn groups_orders_groups_by_primary_start_and_entries_by_position(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo\nthree", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let entries = vec![
            DiagnosticEntry::new(
                snapshot.anchor_before(0)..snapshot.anchor_before(3),
                diagnostic("g1-related-start", 1, false),
            ),
            DiagnosticEntry::new(
                snapshot.anchor_before(4)..snapshot.anchor_before(7),
                diagnostic("g1-primary", 1, true),
            ),
            DiagnosticEntry::new(
                snapshot.anchor_before(8)..snapshot.anchor_before(13),
                diagnostic("g1-related-end", 1, false),
            ),
            DiagnosticEntry::new(
                snapshot.anchor_before(10)..snapshot.anchor_before(12),
                diagnostic("g2-primary", 2, true),
            ),
        ];
        let set = DiagnosticSet::from_sorted_entries(entries, &snapshot);
        let mut output = Vec::new();
        set.groups(LanguageServerId(3), &mut output, &snapshot);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].0, LanguageServerId(3));
        assert_eq!(output[1].0, LanguageServerId(3));

        let group1 = &output[0].1;
        assert_eq!(group1.primary_ix, 1);
        let group1_messages: Vec<_> = group1
            .entries
            .iter()
            .map(|entry| entry.diagnostic.message.as_str())
            .collect();
        assert_eq!(
            group1_messages,
            vec!["g1-related-start", "g1-primary", "g1-related-end"]
        );

        let group2 = &output[1].1;
        assert_eq!(group2.primary_ix, 0);
        assert_eq!(group2.entries.len(), 1);
        assert_eq!(group2.entries[0].diagnostic.message.as_str(), "g2-primary");
    }

    #[gpui::test]
    fn groups_skips_groups_without_a_primary_diagnostic(cx: &mut TestAppContext) {
        let buffer = cx.new(|cx| Buffer::local("one\ntwo", cx));
        let snapshot = buffer.read_with(cx, |buffer, _| buffer.snapshot());
        let entries = vec![
            DiagnosticEntry::new(
                snapshot.anchor_before(0)..snapshot.anchor_before(3),
                diagnostic("no-primary", 1, false),
            ),
            DiagnosticEntry::new(
                snapshot.anchor_before(4)..snapshot.anchor_before(7),
                diagnostic("primary", 2, true),
            ),
        ];
        let set = DiagnosticSet::from_sorted_entries(entries, &snapshot);
        let mut output = Vec::new();
        set.groups(LanguageServerId(0), &mut output, &snapshot);
        assert_eq!(output.len(), 1);
        assert_eq!(
            output[0].1.entries[0].diagnostic.message.as_str(),
            "primary"
        );
    }

    #[test]
    fn map_coordinates_maps_range_and_related_information() {
        let related = Arc::from([RelatedInformation {
            location: RelatedLocation::InBuffer(1..2),
            message: "see also".to_string(),
        }]);
        let entry = DiagnosticEntry {
            range: 2..5,
            diagnostic: diagnostic("mapped", 0, true),
            related_information: Some(related),
        };
        let mapped = entry.map_coordinates(|range| (range.start + 10)..(range.end + 10));
        assert_eq!(mapped.range, 12..15);
        assert_eq!(mapped.diagnostic.message.as_str(), "mapped");
        let information = mapped.related_information.expect("related information");
        assert_eq!(information.len(), 1);
        assert_eq!(information[0].message, "see also");
        assert!(matches!(
            &information[0].location,
            RelatedLocation::InBuffer(range) if *range == (11..12)
        ));
    }

    #[test]
    fn diagnostic_entry_ref_to_owned_drops_related_information() {
        let entry = DiagnosticEntry {
            range: 2..5,
            diagnostic: diagnostic("owned", 0, true),
            related_information: Some(Arc::from([RelatedInformation {
                location: RelatedLocation::InBuffer(0..1),
                message: "related".to_string(),
            }])),
        };
        let borrowed = DiagnosticEntryRef {
            range: 2..5,
            diagnostic: &entry.diagnostic,
        };
        let owned = borrowed.to_owned();
        assert_eq!(owned.range, 2..5);
        assert_eq!(owned.diagnostic, entry.diagnostic);
        assert!(owned.related_information.is_none());
    }

    #[test]
    fn diagnostic_entry_ref_compares_equal_to_entry_with_same_range_and_diagnostic() {
        let diag = diagnostic("same", 0, true);
        let entry = DiagnosticEntry::new(1..4, diag.clone());
        let entry_ref = DiagnosticEntryRef {
            range: 1..4,
            diagnostic: &diag,
        };
        assert_eq!(entry_ref, entry);
        assert_eq!(entry, entry_ref);
        let other = DiagnosticEntryRef {
            range: 2..4,
            diagnostic: &diag,
        };
        assert_ne!(other, entry);
    }

    #[test]
    fn diagnostic_entry_to_lsp_stub_preserves_fields() {
        let mut diag = diagnostic("message", 0, true);
        diag.severity = lsp::DiagnosticSeverity::WARNING;
        diag.source = Some("rustc".to_string());
        diag.code = Some(lsp::NumberOrString::from_string("E0001".to_string()));
        let entry = DiagnosticEntry {
            range: PointUtf16::new(1, 2)..PointUtf16::new(1, 5),
            diagnostic: diag,
            related_information: Some(Arc::from([RelatedInformation {
                location: RelatedLocation::InBuffer(PointUtf16::new(0, 0)..PointUtf16::new(0, 1)),
                message: "related".to_string(),
            }])),
        };
        let uri = <lsp::Uri as std::str::FromStr>::from_str("file:///test.rs").unwrap();
        let lsp_diagnostic = entry.to_lsp_diagnostic_stub(&uri).unwrap();
        assert_eq!(lsp_diagnostic.range.start.line, 1);
        assert_eq!(lsp_diagnostic.range.start.character, 2);
        assert_eq!(lsp_diagnostic.range.end.character, 5);
        assert_eq!(
            lsp_diagnostic.message,
            lsp::DiagnosticMessage::String("message".to_string())
        );
        assert_eq!(
            lsp_diagnostic.severity,
            Some(lsp::DiagnosticSeverity::WARNING)
        );
        assert_eq!(lsp_diagnostic.source.as_deref(), Some("rustc"));
        let related = lsp_diagnostic.related_information.unwrap();
        assert_eq!(related.len(), 1);
        assert_eq!(related[0].message, "related");
        assert_eq!(related[0].location.uri, uri);
    }
}
