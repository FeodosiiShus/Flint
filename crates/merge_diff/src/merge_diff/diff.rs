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

fn enumerate_values<'a>(
    values: impl Iterator<Item = &'a u32>,
    enumerator: &mut HashMap<u32, u32>,
) -> Vec<u32> {
    values
        .map(|value| {
            let next = enumerator.len() as u32 + 1;
            *enumerator.entry(*value).or_insert(next)
        })
        .collect()
}

struct ReindexedBits {
    bits: Bits,
    length: usize,
}

impl ReindexedBits {
    fn new(length: usize) -> Self {
        Self {
            bits: Bits::default(),
            length,
        }
    }

    fn mark_element(&mut self, old_indices: &[usize], position: usize) {
        let Some(&value) = old_indices.get(position) else {
            return;
        };
        self.bits.set_range(value, value + 1, true);
    }

    fn advance(&mut self, old_indices: &[usize], position: usize) -> usize {
        let Some(&value) = old_indices.get(position) else {
            return position + 1;
        };
        let end = old_indices
            .get(position + 1)
            .copied()
            .unwrap_or(self.length);
        self.bits.set_range(value + 1, end, true);
        position + 1
    }

    fn mark_prefix(&mut self, old_indices: &[usize]) {
        let end = old_indices.first().copied().unwrap_or(self.length);
        self.bits.set_range(0, end, true);
    }
}

struct ReindexInput<'a> {
    discarded1: &'a [u32],
    discarded2: &'a [u32],
    old_indices1: &'a [usize],
    old_indices2: &'a [usize],
    changes1: Bits,
    changes2: Bits,
    original_length1: usize,
    original_length2: usize,
}

struct ReindexState<'a> {
    discarded1: &'a [u32],
    discarded2: &'a [u32],
    old_indices1: &'a [usize],
    old_indices2: &'a [usize],
    changes1: &'a Bits,
    changes2: &'a Bits,
    reindexed1: ReindexedBits,
    reindexed2: ReindexedBits,
    x: usize,
    y: usize,
}

impl ReindexState<'_> {
    fn has_work(&self) -> bool {
        self.x < self.discarded1.len() || self.y < self.discarded2.len()
    }

    fn step(&mut self) -> bool {
        if self.x < self.discarded1.len()
            && self.y < self.discarded2.len()
            && !self.changes1.get(self.x)
            && !self.changes2.get(self.y)
        {
            self.x = self.reindexed1.advance(self.old_indices1, self.x);
            self.y = self.reindexed2.advance(self.old_indices2, self.y);
            true
        } else if self.changes1.get(self.x) {
            self.reindexed1.mark_element(self.old_indices1, self.x);
            self.x = self.reindexed1.advance(self.old_indices1, self.x);
            true
        } else if self.changes2.get(self.y) {
            self.reindexed2.mark_element(self.old_indices2, self.y);
            self.y = self.reindexed2.advance(self.old_indices2, self.y);
            true
        } else {
            false
        }
    }

    fn finish(mut self) -> (Bits, Bits) {
        self.reindexed1.mark_prefix(self.old_indices1);
        self.reindexed2.mark_prefix(self.old_indices2);
        (self.reindexed1.bits, self.reindexed2.bits)
    }
}

fn reindex_changes(input: ReindexInput<'_>) -> (Bits, Bits) {
    let ReindexInput {
        discarded1,
        discarded2,
        old_indices1,
        old_indices2,
        changes1,
        changes2,
        original_length1,
        original_length2,
    } = input;
    if discarded1.len() == original_length1 && discarded2.len() == original_length2 {
        return (changes1, changes2);
    }
    let mut state = ReindexState {
        discarded1,
        discarded2,
        old_indices1,
        old_indices2,
        changes1: &changes1,
        changes2: &changes2,
        reindexed1: ReindexedBits::new(original_length1),
        reindexed2: ReindexedBits::new(original_length2),
        x: 0,
        y: 0,
    };
    while state.has_work() {
        if !state.step() {
            break;
        }
    }
    state.finish()
}

fn common_trim(objects1: &[u32], objects2: &[u32]) -> (usize, usize) {
    let start = objects1
        .iter()
        .zip(objects2)
        .take_while(|&(first, second)| first == second)
        .count();
    let remaining = objects1.len().min(objects2.len()) - start;
    let end = objects1
        .iter()
        .rev()
        .zip(objects2.iter().rev())
        .take(remaining)
        .take_while(|&(first, second)| first == second)
        .count();
    (start, end)
}

fn single_change(start: usize, length1: usize, length2: usize) -> Vec<DiffRange> {
    if length1 != 0 || length2 != 0 {
        vec![DiffRange::new(
            start,
            start + length1,
            start,
            start + length2,
        )]
    } else {
        Vec::new()
    }
}

fn diff_discarded(first: &[u32], second: &[u32]) -> Result<(Bits, Bits), ComparisonError> {
    let mut changes1 = Bits::new(first.len());
    let mut changes2 = Bits::new(second.len());
    let myers_result = Myers::new(
        first,
        second,
        0,
        first.len(),
        0,
        second.len(),
        &mut changes1,
        &mut changes2,
    )
    .execute_with_threshold();
    match myers_result {
        Ok(()) => Ok((changes1, changes2)),
        Err(ComparisonError::DiffTooBig) => {
            let mut patience = Patience::new(first, second);
            patience.execute(true)?;
            Ok((patience.changes1, patience.changes2))
        }
        Err(error) => Err(error),
    }
}

struct ChangeCollector<'a> {
    first: &'a Bits,
    second: &'a Bits,
    length1: usize,
    length2: usize,
    start: usize,
    x: usize,
    y: usize,
    shift1: usize,
    shift2: usize,
    result: Vec<DiffRange>,
}

impl ChangeCollector<'_> {
    fn skip_equal(&mut self) {
        let start = self.x;
        while self.x < self.length1
            && self.y < self.length2
            && !self.first.get(self.x)
            && !self.second.get(self.y)
        {
            self.x += 1;
            self.y += 1;
        }
        let count = self.x - start;
        self.shift1 += count;
        self.shift2 += count;
    }

    fn take_deleted(&mut self) -> usize {
        let start = self.x;
        while self.x < self.length1 && self.first.get(self.x) {
            self.x += 1;
        }
        self.x - start
    }

    fn take_inserted(&mut self) -> usize {
        let start = self.y;
        while self.y < self.length2 && self.second.get(self.y) {
            self.y += 1;
        }
        self.y - start
    }

    fn push_range(&mut self, deleted: usize, inserted: usize) {
        self.result.push(DiffRange::new(
            self.start + self.shift1,
            self.start + self.shift1 + deleted,
            self.start + self.shift2,
            self.start + self.shift2 + inserted,
        ));
        self.shift1 += deleted;
        self.shift2 += inserted;
    }

    fn collect_group(&mut self) {
        self.skip_equal();
        let deleted = self.take_deleted();
        let inserted = self.take_inserted();
        if deleted != 0 || inserted != 0 {
            self.push_range(deleted, inserted);
        }
    }

    fn finish(&mut self) {
        let deleted = self.length1 - self.x;
        let inserted = self.length2 - self.y;
        if deleted != 0 || inserted != 0 {
            self.push_range(deleted, inserted);
        }
    }

    fn collect(mut self) -> Vec<DiffRange> {
        while self.x < self.length1 && self.y < self.length2 {
            self.collect_group();
        }
        self.finish();
        self.result
    }
}

pub(crate) fn build_changes(
    objects1: &[u32],
    objects2: &[u32],
) -> Result<Vec<DiffRange>, ComparisonError> {
    let length1 = objects1.len();
    let length2 = objects2.len();
    let (start, end) = common_trim(objects1, objects2);
    let trimmed1 = length1 - start - end;
    let trimmed2 = length2 - start - end;
    if trimmed1 == 0 || trimmed2 == 0 {
        return Ok(single_change(start, trimmed1, trimmed2));
    }
    let mut enumerator = HashMap::new();
    let ints1 = enumerate_values(objects1.iter().skip(start).take(trimmed1), &mut enumerator);
    let ints2 = enumerate_values(objects2.iter().skip(start).take(trimmed2), &mut enumerator);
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
    let (changes1, changes2) = diff_discarded(&discarded1, &discarded2)?;
    let original_length1 = ints1.len();
    let original_length2 = ints2.len();
    let (reindexed1, reindexed2) = reindex_changes(ReindexInput {
        discarded1: &discarded1,
        discarded2: &discarded2,
        old_indices1: &old_indices1,
        old_indices2: &old_indices2,
        changes1,
        changes2,
        original_length1,
        original_length2,
    });
    let collector = ChangeCollector {
        first: &reindexed1,
        second: &reindexed2,
        length1: original_length1,
        length2: original_length2,
        start,
        x: 0,
        y: 0,
        shift1: 0,
        shift2: 0,
        result: Vec::new(),
    };
    Ok(collector.collect())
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

struct SequencePair<'a> {
    first: &'a [u32],
    second: &'a [u32],
}

impl SequencePair<'_> {
    fn same_value(&self, index1: usize, index2: usize) -> bool {
        let (Some(&value1), Some(&value2)) = (self.first.get(index1), self.second.get(index2))
        else {
            return false;
        };
        value1 == value2
    }
}

pub(crate) fn expand(sequence1: &[u32], sequence2: &[u32], range: &DiffRange) -> DiffRange {
    let sequences = SequencePair {
        first: sequence1,
        second: sequence2,
    };
    let mut start1 = range.start1;
    let mut start2 = range.start2;
    let mut end1 = range.end1;
    let mut end2 = range.end2;
    while start1 < end1 && start2 < end2 && sequences.same_value(start1, start2) {
        start1 += 1;
        start2 += 1;
    }
    while start1 < end1 && start2 < end2 && sequences.same_value(end1 - 1, end2 - 1) {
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

    fn add(&mut self, mut range: DiffRange) {
        if let Some((sequence1, sequence2)) = self.expand_over {
            range = expand(sequence1, sequence2, &range);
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
        let DiffRange {
            start1,
            end1,
            start2,
            end2,
        } = range;
        if start1 == end1 && start2 == end2 {
            return;
        }
        debug_assert!(self.index1 <= start1 && self.index2 <= start2);
        if self.index1 != start1 || self.index2 != start2 {
            self.add(DiffRange::new(self.index1, start1, self.index2, start2));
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
