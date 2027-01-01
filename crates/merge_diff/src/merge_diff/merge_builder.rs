use crate::diff::FairDiff;
use crate::range::{DiffRange, MergeRange};

#[derive(Clone, Copy)]
pub(crate) struct TrueEquality<'a> {
    pub(crate) left: &'a [&'a str],
    pub(crate) base: &'a [&'a str],
    pub(crate) right: &'a [&'a str],
}

struct MergeBuilder<'a> {
    true_equality: Option<TrueEquality<'a>>,
    index: [usize; 3],
    changes: Vec<MergeRange>,
}

fn offset_is_true_equal(true_equality: TrueEquality<'_>, start: [usize; 3], offset: usize) -> bool {
    let [start_left, start_base, start_right] = start;
    let Some(base_index) = start_base.checked_add(offset) else {
        return false;
    };
    let Some(base_content) = true_equality.base.get(base_index) else {
        return false;
    };
    let left = start_left
        .checked_add(offset)
        .and_then(|index| true_equality.left.get(index));
    let right = start_right
        .checked_add(offset)
        .and_then(|index| true_equality.right.get(index));
    left == Some(base_content) && right == Some(base_content)
}

impl MergeBuilder<'_> {
    fn add_change(&mut self, start: [usize; 3], end: [usize; 3]) {
        if start[0] == end[0] && start[1] == end[1] && start[2] == end[2] {
            return;
        }
        self.changes.push(MergeRange::new(
            start[0]..end[0],
            start[1]..end[1],
            start[2]..end[2],
        ));
    }

    fn add_ignored_changes(
        &mut self,
        true_equality: TrueEquality,
        start: [usize; 3],
        end: [usize; 3],
    ) {
        let [start_left, start_base, start_right] = start;
        let count = end[1].saturating_sub(start_base);
        debug_assert!(
            end[0].saturating_sub(start_left) == count
                && end[2].saturating_sub(start_right) == count
        );
        let mut first_ignored_count: Option<usize> = None;
        for offset in 0..count {
            let equal =
                offset_is_true_equal(true_equality, [start_left, start_base, start_right], offset);
            let is_ignored = !equal;
            if is_ignored && first_ignored_count.is_none() {
                first_ignored_count = Some(offset);
            }
            if !is_ignored && let Some(first) = first_ignored_count.take() {
                self.add_change(
                    [start_left + first, start_base + first, start_right + first],
                    [
                        start_left + offset,
                        start_base + offset,
                        start_right + offset,
                    ],
                );
            }
        }
        if let Some(first) = first_ignored_count {
            self.add_change(
                [start_left + first, start_base + first, start_right + first],
                [start_left + count, start_base + count, start_right + count],
            );
        }
    }

    fn process_change(&mut self, start: [usize; 3], end: [usize; 3]) {
        if let Some(true_equality) = self.true_equality {
            let last_end = match self.changes.last() {
                Some(last) => [last.left.end, last.base.end, last.right.end],
                None => [0, 0, 0],
            };
            self.add_ignored_changes(true_equality, last_end, start);
        }
        self.add_change(start, end);
    }

    fn mark_equal(&mut self, start: [usize; 3], end: [usize; 3]) {
        debug_assert!(
            self.index[0] <= start[0] && self.index[1] <= start[1] && self.index[2] <= start[2]
        );
        self.process_change(self.index, start);
        self.index = end;
    }
}

struct MergePositions {
    position1: usize,
    position2: usize,
}

struct MergePair {
    range1: DiffRange,
    range2: DiffRange,
}

fn next_pair(
    unchanged1: &[DiffRange],
    unchanged2: &[DiffRange],
    positions: &MergePositions,
) -> Option<(DiffRange, DiffRange)> {
    Some((
        unchanged1.get(positions.position1).copied()?,
        unchanged2.get(positions.position2).copied()?,
    ))
}

fn advance_positions(
    builder: &mut MergeBuilder<'_>,
    positions: &mut MergePositions,
    pair: MergePair,
) {
    let MergePair { range1, range2 } = pair;
    if range1.end1 <= range2.start1 {
        positions.position1 += 1;
        return;
    }
    if range2.end1 <= range1.start1 {
        positions.position2 += 1;
        return;
    }
    let start_base = range1.start1.max(range2.start1);
    let end_base = range1.end1.min(range2.end1);
    let count = end_base.saturating_sub(start_base);
    let start_left = range1.start2 + start_base.saturating_sub(range1.start1);
    let start_right = range2.start2 + start_base.saturating_sub(range2.start1);
    builder.mark_equal(
        [start_left, start_base, start_right],
        [start_left + count, end_base, start_right + count],
    );
    if range1.end1 <= range2.end1 {
        positions.position1 += 1;
    } else {
        positions.position2 += 1;
    }
}

pub(crate) fn build_merge(
    base_to_left: &FairDiff,
    base_to_right: &FairDiff,
    true_equality: Option<TrueEquality>,
) -> Vec<MergeRange> {
    debug_assert!(base_to_left.length1 == base_to_right.length1);
    let unchanged1 = base_to_left.unchanged();
    let unchanged2 = base_to_right.unchanged();
    let mut builder = MergeBuilder {
        true_equality,
        index: [0, 0, 0],
        changes: Vec::new(),
    };
    let mut positions = MergePositions {
        position1: 0,
        position2: 0,
    };
    while let Some((range1, range2)) = next_pair(&unchanged1, &unchanged2, &positions) {
        advance_positions(&mut builder, &mut positions, MergePair { range1, range2 });
    }
    debug_assert!(
        builder.index[0] <= base_to_left.length2
            && builder.index[1] <= base_to_left.length1
            && builder.index[2] <= base_to_right.length2
    );
    builder.process_change(
        builder.index,
        [
            base_to_left.length2,
            base_to_left.length1,
            base_to_right.length2,
        ],
    );
    builder.changes
}
