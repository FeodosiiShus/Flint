use std::collections::{HashMap, HashSet};

use crate::lcs::{Bits, Myers, Patience};
use crate::range::DiffRange;
use crate::{CancellationChecker, ComparisonError};

#[derive(Clone, Debug)]
pub(crate) struct FairDiff {
    pub(crate) changes: Vec<DiffRange>,
    pub(crate) length1: usize,
    pub(crate) length2: usize,
}

impl FairDiff {
    pub(crate) fn new(changes: Vec<DiffRange>, length1: usize, length2: usize) -> Self {
        Self {
            changes,
            length1,
            length2,
        }
    }

    pub(crate) fn from_unchanged(ranges: &[DiffRange], length1: usize, length2: usize) -> Self {
        let mut changes = Vec::new();
        let mut last1 = 0;
        let mut last2 = 0;
        for range in ranges {
            if range.start1 != last1 || range.start2 != last2 {
                changes.push(DiffRange::new(last1, range.start1, last2, range.start2));
            }
            last1 = range.end1;
            last2 = range.end2;
        }
        if last1 != length1 || last2 != length2 {
            changes.push(DiffRange::new(last1, length1, last2, length2));
        }
        Self::new(changes, length1, length2)
    }

    pub(crate) fn unchanged(&self) -> Vec<DiffRange> {
        let mut ranges = Vec::new();
        let mut last1 = 0;
        let mut last2 = 0;
        for change in &self.changes {
            if change.start1 != last1 || change.start2 != last2 {
                ranges.push(DiffRange::new(last1, change.start1, last2, change.start2));
            }
            last1 = change.end1;
            last2 = change.end2;
        }
        if last1 != self.length1 || last2 != self.length2 {
            ranges.push(DiffRange::new(last1, self.length1, last2, self.length2));
        }
        ranges
    }
}

fn discard(needed: &[u32], to_discard: &[u32]) -> (Vec<u32>, Vec<usize>) {
    let needed: HashSet<u32> = needed.iter().copied().collect();
    let mut kept = Vec::new();
    let mut original_indices = Vec::new();
    for (index, value) in to_discard.iter().enumerate() {
        if needed.contains(value) {
            kept.push(*value);
            original_indices.push(index);
        }
    }
    (kept, original_indices)
}

fn enumerate_values(values: &[u32], enumerator: &mut HashMap<u32, u32>) -> Vec<u32> {
    values
        .iter()
        .map(|value| {
            let next = enumerator.len() as u32 + 1;
            *enumerator.entry(*value).or_insert(next)
        })
        .collect()
}

struct RangeMark<'a> {
    indices: &'a [usize],
    changes: &'a mut Bits,
    length: usize,
}

fn increment_changed_range(mark: &mut RangeMark<'_>, position: usize) -> usize {
    let indices = mark.indices;
    let changes = &mut *mark.changes;
    let length = mark.length;
    let Some(&start_index) = indices.get(position) else {
        return position + 1;
    };
    if let Some(&end_index) = indices.get(position + 1) {
        changes.set_range(start_index + 1, end_index, true);
    } else {
        changes.set_range(start_index + 1, length, true);
    }
    position + 1
}

fn common_prefix(objects1: &[u32], objects2: &[u32]) -> usize {
    let shorter = objects1.len().min(objects2.len());
    let mut start = 0;
    while start < shorter {
        let Some(left) = objects1.get(start) else {
            break;
        };
        let Some(right) = objects2.get(start) else {
            break;
        };
        if left != right {
            break;
        }
        start += 1;
    }
    start
}

fn common_suffix(objects1: &[u32], objects2: &[u32], start: usize) -> usize {
    let mut end = 0;
    let remaining = objects1.len().min(objects2.len()).saturating_sub(start);
    while end < remaining {
        let Some(left_index) = objects1.len().checked_sub(end + 1) else {
            break;
        };
        let Some(right_index) = objects2.len().checked_sub(end + 1) else {
            break;
        };
        let Some(left) = objects1.get(left_index) else {
            break;
        };
        let Some(right) = objects2.get(right_index) else {
            break;
        };
        if left != right {
            break;
        }
        end += 1;
    }
    end
}

fn mark_reindexed_change(
    mark: &mut RangeMark<'_>,
    old_indices: &[usize],
    position: usize,
) -> usize {
    if let Some(&index) = old_indices.get(position) {
        mark.changes.set_range(index, index + 1, true);
    }
    increment_changed_range(mark, position)
}

struct ReindexInput<'a> {
    discarded1: &'a [u32],
    discarded2: &'a [u32],
    changes1: &'a Bits,
    changes2: &'a Bits,
    old_indices1: &'a [usize],
    old_indices2: &'a [usize],
    original_length1: usize,
    original_length2: usize,
}

fn mark_reindexed_prefix(discarded: &[u32], old_indices: &[usize], mark: &mut RangeMark<'_>) {
    if discarded.is_empty() {
        mark.changes.set_range(0, mark.length, true);
    } else if let Some(&index) = old_indices.first() {
        mark.changes.set_range(0, index, true);
    }
}

fn reindex_step(
    positions: &mut [usize; 2],
    input: &ReindexInput<'_>,
    marks: &mut [RangeMark<'_>; 2],
) -> bool {
    let [x, y] = *positions;
    let left_changed = x < input.discarded1.len() && input.changes1.get(x);
    let right_changed = y < input.discarded2.len() && input.changes2.get(y);
    match (left_changed, right_changed) {
        (false, false) if x < input.discarded1.len() && y < input.discarded2.len() => {
            positions[0] = increment_changed_range(&mut marks[0], x);
            positions[1] = increment_changed_range(&mut marks[1], y);
            true
        }
        (true, _) => {
            positions[0] = mark_reindexed_change(&mut marks[0], input.old_indices1, x);
            true
        }
        (_, true) => {
            positions[1] = mark_reindexed_change(&mut marks[1], input.old_indices2, y);
            true
        }
        _ => false,
    }
}

fn reindex_changes(input: ReindexInput<'_>) -> (Bits, Bits) {
    let mut reindexed1 = Bits::default();
    let mut reindexed2 = Bits::default();
    let mut positions = [0_usize, 0_usize];
    let mut marks = [
        RangeMark {
            indices: input.old_indices1,
            changes: &mut reindexed1,
            length: input.original_length1,
        },
        RangeMark {
            indices: input.old_indices2,
            changes: &mut reindexed2,
            length: input.original_length2,
        },
    ];
    while positions[0] < input.discarded1.len() || positions[1] < input.discarded2.len() {
        if !reindex_step(&mut positions, &input, &mut marks) {
            break;
        }
    }
    mark_reindexed_prefix(input.discarded1, input.old_indices1, &mut marks[0]);
    mark_reindexed_prefix(input.discarded2, input.old_indices2, &mut marks[1]);
    (reindexed1, reindexed2)
}

fn compute_diff_changes(
    discarded1: &[u32],
    discarded2: &[u32],
) -> Result<(Bits, Bits), ComparisonError> {
    let mut myers_changes1 = Bits::new(discarded1.len());
    let mut myers_changes2 = Bits::new(discarded2.len());
    let myers_result = Myers::new(
        discarded1,
        discarded2,
        0,
        discarded1.len(),
        0,
        discarded2.len(),
        &mut myers_changes1,
        &mut myers_changes2,
    )
    .execute_with_threshold();
    match myers_result {
        Ok(()) => Ok((myers_changes1, myers_changes2)),
        Err(ComparisonError::DiffTooBig) => {
            let mut patience = Patience::new(discarded1, discarded2);
            patience.execute(true)?;
            Ok((patience.changes1, patience.changes2))
        }
        Err(error) => Err(error),
    }
}

struct SkipState<'a> {
    bits1: &'a Bits,
    bits2: &'a Bits,
    x: &'a mut usize,
    y: &'a mut usize,
    l1: usize,
    l2: usize,
}

fn skip_equal(state: &mut SkipState<'_>) {
    while *state.x < state.l1
        && *state.y < state.l2
        && !state.bits1.get(*state.x)
        && !state.bits2.get(*state.y)
    {
        *state.x += 1;
        *state.y += 1;
    }
}

fn skip_changes(bits: &Bits, index: &mut usize, limit: usize) -> usize {
    let mut count = 0;
    while *index < limit && bits.get(*index) {
        count += 1;
        *index += 1;
    }
    count
}

struct CollectResultInput<'a> {
    start: usize,
    original_length1: usize,
    original_length2: usize,
    reindexed1: &'a Bits,
    reindexed2: &'a Bits,
}

fn collect_result(input: CollectResultInput<'_>) -> Vec<DiffRange> {
    let CollectResultInput {
        start,
        original_length1,
        original_length2,
        reindexed1,
        reindexed2,
    } = input;
    let mut result = Vec::new();
    let mut x = 0;
    let mut y = 0;
    let mut shift1 = 0;
    let mut shift2 = 0;
    while x < original_length1 && y < original_length2 {
        let equal_start = x;
        skip_equal(&mut SkipState {
            bits1: reindexed1,
            bits2: reindexed2,
            x: &mut x,
            y: &mut y,
            l1: original_length1,
            l2: original_length2,
        });
        shift1 += x - equal_start;
        shift2 += x - equal_start;
        let deleted = skip_changes(reindexed1, &mut x, original_length1);
        let inserted = skip_changes(reindexed2, &mut y, original_length2);
        if deleted != 0 || inserted != 0 {
            result.push(DiffRange::new(
                start + shift1,
                start + shift1 + deleted,
                start + shift2,
                start + shift2 + inserted,
            ));
            shift1 += deleted;
            shift2 += inserted;
        }
    }
    if x != original_length1 || y != original_length2 {
        result.push(DiffRange::new(
            start + shift1,
            start + original_length1,
            start + shift2,
            start + original_length2,
        ));
    }
    result
}

fn trimmed_slice(
    objects: &[u32],
    range: std::ops::Range<usize>,
) -> Result<&[u32], ComparisonError> {
    objects
        .get(range)
        .ok_or_else(|| ComparisonError::DiffTooBig)
}

fn single_trimmed_change(start: usize, trimmed: (usize, usize)) -> Option<Vec<DiffRange>> {
    let (trimmed1, trimmed2) = trimmed;
    if trimmed1 == 0 && trimmed2 == 0 {
        return Some(Vec::new());
    }
    if trimmed1 == 0 || trimmed2 == 0 {
        return Some(vec![DiffRange::new(
            start,
            start + trimmed1,
            start,
            start + trimmed2,
        )]);
    }
    None
}

struct ReindexState<'a> {
    discarded1: &'a [u32],
    discarded2: &'a [u32],
    old_indices1: &'a [usize],
    old_indices2: &'a [usize],
    original_length1: usize,
    original_length2: usize,
}

fn reindexed_or_same(state: ReindexState<'_>, changes: (Bits, Bits)) -> (Bits, Bits) {
    let (changes1, changes2) = changes;
    if state.discarded1.len() == state.original_length1
        && state.discarded2.len() == state.original_length2
    {
        return (changes1, changes2);
    }
    reindex_changes(ReindexInput {
        discarded1: state.discarded1,
        discarded2: state.discarded2,
        changes1: &changes1,
        changes2: &changes2,
        old_indices1: state.old_indices1,
        old_indices2: state.old_indices2,
        original_length1: state.original_length1,
        original_length2: state.original_length2,
    })
}

pub(crate) fn build_changes(
    objects1: &[u32],
    objects2: &[u32],
) -> Result<Vec<DiffRange>, ComparisonError> {
    let start = common_prefix(objects1, objects2);
    let end = common_suffix(objects1, objects2, start);
    let trimmed1 = objects1.len().saturating_sub(start).saturating_sub(end);
    let trimmed2 = objects2.len().saturating_sub(start).saturating_sub(end);
    if let Some(result) = single_trimmed_change(start, (trimmed1, trimmed2)) {
        return Ok(result);
    }
    let slice1 = trimmed_slice(objects1, start..objects1.len().saturating_sub(end))?;
    let slice2 = trimmed_slice(objects2, start..objects2.len().saturating_sub(end))?;
    let mut enumerator = HashMap::new();
    let ints1 = enumerate_values(slice1, &mut enumerator);
    let ints2 = enumerate_values(slice2, &mut enumerator);
    let (discarded1, old_indices1) = discard(&ints2, &ints1);
    let (discarded2, old_indices2) = discard(&discarded1, &ints2);
    if discarded1.is_empty() && discarded2.is_empty() {
        return Ok(vec![DiffRange::new(
            start,
            start + ints1.len(),
            start,
            start + ints2.len(),
        )]);
    }
    let changes = compute_diff_changes(&discarded1, &discarded2)?;
    let original_lengths = (ints1.len(), ints2.len());
    let (reindexed1, reindexed2) = reindexed_or_same(
        ReindexState {
            discarded1: &discarded1,
            discarded2: &discarded2,
            old_indices1: &old_indices1,
            old_indices2: &old_indices2,
            original_length1: original_lengths.0,
            original_length2: original_lengths.1,
        },
        changes,
    );
    Ok(collect_result(CollectResultInput {
        start,
        original_length1: original_lengths.0,
        original_length2: original_lengths.1,
        reindexed1: &reindexed1,
        reindexed2: &reindexed2,
    }))
}

pub(crate) fn diff(
    first: &[u32],
    second: &[u32],
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    crate::check_canceled(cancel)?;
    Ok(FairDiff::new(
        build_changes(first, second)?,
        first.len(),
        second.len(),
    ))
}

pub(crate) struct ExpandInput<'a> {
    pub(crate) sequence1: &'a [u32],
    pub(crate) sequence2: &'a [u32],
    pub(crate) start1: usize,
    pub(crate) start2: usize,
    pub(crate) end1: usize,
    pub(crate) end2: usize,
}

struct SameValue<'a> {
    seq1: &'a [u32],
    seq2: &'a [u32],
}

fn same_value(input: SameValue<'_>, indices: (usize, usize)) -> bool {
    matches!((input.seq1.get(indices.0), input.seq2.get(indices.1)), (Some(left), Some(right)) if left == right)
}

pub(crate) fn expand(input: ExpandInput<'_>) -> DiffRange {
    let ExpandInput {
        sequence1,
        sequence2,
        mut start1,
        mut start2,
        mut end1,
        mut end2,
    } = input;
    while start1 < end1
        && start2 < end2
        && same_value(
            SameValue {
                seq1: sequence1,
                seq2: sequence2,
            },
            (start1, start2),
        )
    {
        start1 += 1;
        start2 += 1;
    }
    while start1 < end1 && start2 < end2 {
        let (Some(left_index), Some(right_index)) = (end1.checked_sub(1), end2.checked_sub(1))
        else {
            break;
        };
        if !same_value(
            SameValue {
                seq1: sequence1,
                seq2: sequence2,
            },
            (left_index, right_index),
        ) {
            break;
        }
        end1 -= 1;
        end2 -= 1;
    }
    DiffRange::new(start1, end1, start2, end2)
}

pub(crate) struct ChangeBuilder<'a> {
    length1: usize,
    length2: usize,
    index1: usize,
    index2: usize,
    changes: Vec<DiffRange>,
    expand_over: Option<(&'a [u32], &'a [u32])>,
}

impl<'a> ChangeBuilder<'a> {
    pub(crate) fn new(length1: usize, length2: usize) -> Self {
        Self {
            length1,
            length2,
            index1: 0,
            index2: 0,
            changes: Vec::new(),
            expand_over: None,
        }
    }

    pub(crate) fn expanding(
        length1: usize,
        length2: usize,
        sequence1: &'a [u32],
        sequence2: &'a [u32],
    ) -> Self {
        Self {
            expand_over: Some((sequence1, sequence2)),
            ..Self::new(length1, length2)
        }
    }

    pub(crate) fn index1(&self) -> usize {
        self.index1
    }

    pub(crate) fn index2(&self) -> usize {
        self.index2
    }

    fn add(&mut self, range: DiffRange) {
        let mut range = range;
        if let Some((sequence1, sequence2)) = self.expand_over {
            range = expand(ExpandInput {
                sequence1,
                sequence2,
                start1: range.start1,
                start2: range.start2,
                end1: range.end1,
                end2: range.end2,
            });
            if range.is_empty() {
                return;
            }
        }
        self.changes.push(range);
    }

    pub(crate) fn mark_equal(&mut self, index1: usize, index2: usize, count: usize) {
        self.mark_equal_ranges(DiffRange::new(
            index1,
            index1 + count,
            index2,
            index2 + count,
        ));
    }

    pub(crate) fn mark_equal_ranges(&mut self, range: DiffRange) {
        let (index1, index2, end1, end2) = (range.start1, range.start2, range.end1, range.end2);
        if index1 == end1 && index2 == end2 {
            return;
        }
        debug_assert!(self.index1 <= index1 && self.index2 <= index2);
        if self.index1 != index1 || self.index2 != index2 {
            self.add(DiffRange::new(self.index1, index1, self.index2, index2));
        }
        self.index1 = end1;
        self.index2 = end2;
    }

    pub(crate) fn finish(mut self) -> FairDiff {
        if self.length1 != self.index1 || self.length2 != self.index2 {
            self.add(DiffRange::new(
                self.index1,
                self.length1,
                self.index2,
                self.length2,
            ));
            self.index1 = self.length1;
            self.index2 = self.length2;
        }
        FairDiff::new(self.changes, self.length1, self.length2)
    }
}
