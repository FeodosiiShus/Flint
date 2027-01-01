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

struct IncrementInput<'a> {
    indices: &'a [usize],
    position: usize,
    changes: &'a mut Bits,
    length: usize,
}

fn increment_changed_range(input: IncrementInput<'_>) -> usize {
    if let Some(&current) = input.indices.get(input.position) {
        let end = input
            .indices
            .get(input.position + 1)
            .copied()
            .unwrap_or(input.length);
        input.changes.set_range(current + 1, end, true);
    }
    input.position + 1
}

fn mark_leading_changed(bits: &mut Bits, old_indices: &[usize], original_length: usize) {
    let end = old_indices.first().copied().unwrap_or(original_length);
    bits.set_range(0, end, true);
}

struct ReindexInput<'a> {
    changes1: Bits,
    changes2: Bits,
    old_indices1: &'a [usize],
    old_indices2: &'a [usize],
    original_length1: usize,
    original_length2: usize,
}

struct ReindexState<'a> {
    input: ReindexInput<'a>,
    reindexed1: Bits,
    reindexed2: Bits,
    x: usize,
    y: usize,
}

fn reindex_both_unchanged(state: &mut ReindexState<'_>) {
    state.x = increment_changed_range(IncrementInput {
        indices: state.input.old_indices1,
        position: state.x,
        changes: &mut state.reindexed1,
        length: state.input.original_length1,
    });
    state.y = increment_changed_range(IncrementInput {
        indices: state.input.old_indices2,
        position: state.y,
        changes: &mut state.reindexed2,
        length: state.input.original_length2,
    });
}

fn reindex_changed_left(state: &mut ReindexState<'_>) -> bool {
    let Some(&current) = state.input.old_indices1.get(state.x) else {
        return false;
    };
    state.reindexed1.set_range(current, current + 1, true);
    state.x = increment_changed_range(IncrementInput {
        indices: state.input.old_indices1,
        position: state.x,
        changes: &mut state.reindexed1,
        length: state.input.original_length1,
    });
    true
}

fn reindex_changed_right(state: &mut ReindexState<'_>) -> bool {
    let Some(&current) = state.input.old_indices2.get(state.y) else {
        return false;
    };
    state.reindexed2.set_range(current, current + 1, true);
    state.y = increment_changed_range(IncrementInput {
        indices: state.input.old_indices2,
        position: state.y,
        changes: &mut state.reindexed2,
        length: state.input.original_length2,
    });
    true
}

fn reindex_step(state: &mut ReindexState<'_>) -> bool {
    let input = &state.input;
    if state.x < input.old_indices1.len()
        && state.y < input.old_indices2.len()
        && !input.changes1.get(state.x)
        && !input.changes2.get(state.y)
    {
        reindex_both_unchanged(state);
        return true;
    }
    if input.changes1.get(state.x) {
        return reindex_changed_left(state);
    }
    if input.changes2.get(state.y) {
        return reindex_changed_right(state);
    }
    false
}

fn reindex_changes(input: ReindexInput<'_>) -> (Bits, Bits) {
    let len1 = input.old_indices1.len();
    let len2 = input.old_indices2.len();
    let mut state = ReindexState {
        input,
        reindexed1: Bits::default(),
        reindexed2: Bits::default(),
        x: 0,
        y: 0,
    };
    while state.x < len1 || state.y < len2 {
        if !reindex_step(&mut state) {
            break;
        }
    }
    mark_leading_changed(
        &mut state.reindexed1,
        state.input.old_indices1,
        state.input.original_length1,
    );
    mark_leading_changed(
        &mut state.reindexed2,
        state.input.old_indices2,
        state.input.original_length2,
    );
    (state.reindexed1, state.reindexed2)
}

struct MyersInput<'a> {
    discarded1: &'a [u32],
    discarded2: &'a [u32],
}

fn run_myers(input: MyersInput<'_>) -> Result<(Bits, Bits), ComparisonError> {
    let mut changes1 = Bits::new(input.discarded1.len());
    let mut changes2 = Bits::new(input.discarded2.len());
    let result = Myers::new(
        input.discarded1,
        input.discarded2,
        0,
        input.discarded1.len(),
        0,
        input.discarded2.len(),
        &mut changes1,
        &mut changes2,
    )
    .execute_with_threshold();
    match result {
        Ok(()) => Ok((changes1, changes2)),
        Err(ComparisonError::DiffTooBig) => {
            let mut patience = Patience::new(input.discarded1, input.discarded2);
            patience.execute(true)?;
            Ok((patience.changes1, patience.changes2))
        }
        Err(error) => Err(error),
    }
}

fn common_affix_lengths(objects1: &[u32], objects2: &[u32]) -> (usize, usize) {
    let start = objects1
        .iter()
        .zip(objects2.iter())
        .take_while(|(first, second)| first == second)
        .count();
    let rest1 = objects1.get(start..).unwrap_or(&[]);
    let rest2 = objects2.get(start..).unwrap_or(&[]);
    let end = rest1
        .iter()
        .rev()
        .zip(rest2.iter().rev())
        .take_while(|(first, second)| first == second)
        .count();
    (start, end)
}

fn trimmed_changes(start: usize, trimmed1: usize, trimmed2: usize) -> Option<Vec<DiffRange>> {
    if trimmed1 != 0 && trimmed2 != 0 {
        return None;
    }
    if trimmed1 == 0 && trimmed2 == 0 {
        return Some(Vec::new());
    }
    Some(vec![DiffRange::new(
        start,
        start + trimmed1,
        start,
        start + trimmed2,
    )])
}

struct CollectInput<'a> {
    reindexed1: &'a Bits,
    reindexed2: &'a Bits,
    original_length1: usize,
    original_length2: usize,
    start: usize,
}

struct CollectState<'a> {
    input: CollectInput<'a>,
    x: usize,
    y: usize,
    shift1: usize,
    shift2: usize,
    result: Vec<DiffRange>,
}

fn advance_equal(state: &mut CollectState<'_>) {
    let equal_start = state.x;
    while state.x < state.input.original_length1
        && state.y < state.input.original_length2
        && !state.input.reindexed1.get(state.x)
        && !state.input.reindexed2.get(state.y)
    {
        state.x += 1;
        state.y += 1;
    }
    if state.x > equal_start {
        state.shift1 += state.x - equal_start;
        state.shift2 += state.x - equal_start;
    }
}

fn advance_deleted(state: &mut CollectState<'_>) -> usize {
    let mut count = 0;
    while state.x < state.input.original_length1 && state.input.reindexed1.get(state.x) {
        state.x += 1;
        count += 1;
    }
    count
}

fn advance_inserted(state: &mut CollectState<'_>) -> usize {
    let mut count = 0;
    while state.y < state.input.original_length2 && state.input.reindexed2.get(state.y) {
        state.y += 1;
        count += 1;
    }
    count
}

fn collect_changes(input: CollectInput<'_>) -> Vec<DiffRange> {
    let mut state = CollectState {
        input,
        x: 0,
        y: 0,
        shift1: 0,
        shift2: 0,
        result: Vec::new(),
    };
    while state.x < state.input.original_length1 && state.y < state.input.original_length2 {
        advance_equal(&mut state);
        let deleted = advance_deleted(&mut state);
        let inserted = advance_inserted(&mut state);
        if deleted != 0 || inserted != 0 {
            state.result.push(DiffRange::new(
                state.input.start + state.shift1,
                state.input.start + state.shift1 + deleted,
                state.input.start + state.shift2,
                state.input.start + state.shift2 + inserted,
            ));
            state.shift1 += deleted;
            state.shift2 += inserted;
        }
    }
    if state.x != state.input.original_length1 || state.y != state.input.original_length2 {
        state.result.push(DiffRange::new(
            state.input.start + state.shift1,
            state.input.start + state.shift1 + (state.input.original_length1 - state.x),
            state.input.start + state.shift2,
            state.input.start + state.shift2 + (state.input.original_length2 - state.y),
        ));
    }
    state.result
}

pub(crate) fn build_changes(
    objects1: &[u32],
    objects2: &[u32],
) -> Result<Vec<DiffRange>, ComparisonError> {
    let length1 = objects1.len();
    let length2 = objects2.len();
    let (start, end) = common_affix_lengths(objects1, objects2);
    let trimmed1 = length1.saturating_sub(start + end);
    let trimmed2 = length2.saturating_sub(start + end);
    if let Some(changes) = trimmed_changes(start, trimmed1, trimmed2) {
        return Ok(changes);
    }
    let mut enumerator = HashMap::new();
    let ints1 = enumerate_values(
        objects1
            .get(start..length1.saturating_sub(end))
            .unwrap_or(&[]),
        &mut enumerator,
    );
    let ints2 = enumerate_values(
        objects2
            .get(start..length2.saturating_sub(end))
            .unwrap_or(&[]),
        &mut enumerator,
    );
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
    let original_length1 = ints1.len();
    let original_length2 = ints2.len();
    let (changes1, changes2) = run_myers(MyersInput {
        discarded1: &discarded1,
        discarded2: &discarded2,
    })?;
    let (reindexed1, reindexed2) =
        if discarded1.len() == original_length1 && discarded2.len() == original_length2 {
            (changes1, changes2)
        } else {
            reindex_changes(ReindexInput {
                changes1,
                changes2,
                old_indices1: &old_indices1,
                old_indices2: &old_indices2,
                original_length1,
                original_length2,
            })
        };
    Ok(collect_changes(CollectInput {
        reindexed1: &reindexed1,
        reindexed2: &reindexed2,
        original_length1,
        original_length2,
        start,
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
    pub(crate) first: &'a [u32],
    pub(crate) second: &'a [u32],
    pub(crate) range: DiffRange,
}

pub(crate) fn expand(input: ExpandInput<'_>) -> DiffRange {
    let first = input
        .first
        .get(input.range.start1..input.range.end1)
        .unwrap_or(&[]);
    let second = input
        .second
        .get(input.range.start2..input.range.end2)
        .unwrap_or(&[]);
    let forward = first
        .iter()
        .zip(second.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let rest1 = first.get(forward..).unwrap_or(&[]);
    let rest2 = second.get(forward..).unwrap_or(&[]);
    let backward = rest1
        .iter()
        .rev()
        .zip(rest2.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    DiffRange::new(
        input.range.start1 + forward,
        input.range.end1.saturating_sub(backward),
        input.range.start2 + forward,
        input.range.end2.saturating_sub(backward),
    )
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
                first: sequence1,
                second: sequence2,
                range,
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
        if range.start1 == range.end1 && range.start2 == range.end2 {
            return;
        }
        debug_assert!(self.index1 <= range.start1 && self.index2 <= range.start2);
        if self.index1 != range.start1 || self.index2 != range.start2 {
            self.add(DiffRange::new(
                self.index1,
                range.start1,
                self.index2,
                range.start2,
            ));
        }
        self.index1 = range.end1;
        self.index2 = range.end2;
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
