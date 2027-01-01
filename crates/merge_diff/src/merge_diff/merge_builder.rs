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
        let count = end[1] - start[1];
        debug_assert!(end[0] - start[0] == count && end[2] - start[2] == count);
        let base_lines = true_equality.base.get(start[1]..end[1]);
        let left_lines = true_equality.left.get(start[0]..end[0]);
        let right_lines = true_equality.right.get(start[2]..end[2]);
        let segments = match (base_lines, left_lines, right_lines) {
            (Some(base), Some(left), Some(right))
                if base.len() == count && base.len() == left.len() && base.len() == right.len() =>
            {
                ignored_segments(base, left, right)
            }
            _ => {
                self.add_change(start, end);
                return;
            }
        };
        for (first, last) in segments {
            self.add_change(
                [start[0] + first, start[1] + first, start[2] + first],
                [start[0] + last, start[1] + last, start[2] + last],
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

    fn process_overlaps(&mut self, unchanged1: &[DiffRange], unchanged2: &[DiffRange]) {
        let mut position1 = 0;
        let mut position2 = 0;
        while position1 < unchanged1.len() && position2 < unchanged2.len() {
            let Some(range1) = unchanged1.get(position1).copied() else {
                break;
            };
            let Some(range2) = unchanged2.get(position2).copied() else {
                break;
            };
            if range1.end1 <= range2.start1 {
                position1 += 1;
                continue;
            }
            if range2.end1 <= range1.start1 {
                position2 += 1;
                continue;
            }
            let start_base = range1.start1.max(range2.start1);
            let end_base = range1.end1.min(range2.end1);
            let count = end_base - start_base;
            let start_left = range1.start2 + start_base - range1.start1;
            let start_right = range2.start2 + start_base - range2.start1;
            self.mark_equal(
                [start_left, start_base, start_right],
                [start_left + count, end_base, start_right + count],
            );
            if range1.end1 <= range2.end1 {
                position1 += 1;
            } else {
                position2 += 1;
            }
        }
    }
}

fn ignored_segments(base: &[&str], left: &[&str], right: &[&str]) -> Vec<(usize, usize)> {
    let mut segments = Vec::new();
    let mut first_ignored_count: Option<usize> = None;
    for (offset, ((base_content, left_content), right_content)) in
        base.iter().zip(left).zip(right).enumerate()
    {
        let is_ignored = !(*base_content == *left_content && *base_content == *right_content);
        if is_ignored && first_ignored_count.is_none() {
            first_ignored_count = Some(offset);
        }
        if !is_ignored && let Some(first) = first_ignored_count.take() {
            segments.push((first, offset));
        }
    }
    if let Some(first) = first_ignored_count {
        segments.push((first, base.len()));
    }
    segments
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
    builder.process_overlaps(&unchanged1, &unchanged2);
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
