use std::borrow::Cow;
use std::collections::HashMap;

use crate::chunk_optimizer::{
    OptimizeLineInput, UNIMPORTANT_LINE_CHAR_COUNT, optimize_line_chunks,
};
use crate::diff::{ChangeBuilder, ExpandInput, FairDiff, diff, expand};
use crate::merge_builder::{TrueEquality, build_merge};
use crate::range::{DiffRange, MergeRange};
use crate::text::{ComparisonPolicy, remove_whitespace, strip_whitespace_str};
use crate::{CancellationChecker, ComparisonError};

const MAX_ALIGNMENT_SIZE: usize = 10;

pub(crate) struct Lines<'a> {
    pub(crate) contents: Vec<&'a str>,
    pub(crate) keys: Vec<u32>,
    pub(crate) ignore_whitespace_keys: Vec<u32>,
    pub(crate) non_space_chars: Vec<usize>,
}

pub(crate) struct LineInterner<'a> {
    policy: ComparisonPolicy,
    keys: HashMap<Cow<'a, str>, u32>,
    ignore_whitespace_keys: HashMap<Cow<'a, str>, u32>,
}

fn intern<'a>(map: &mut HashMap<Cow<'a, str>, u32>, key: Cow<'a, str>) -> u32 {
    let next = map.len() as u32;
    *map.entry(key).or_insert(next)
}

fn count_non_space_chars(content: &str) -> usize {
    content
        .chars()
        .filter(|character| !matches!(character, ' ' | '\t' | '\n'))
        .map(char::len_utf16)
        .sum()
}

impl<'a> LineInterner<'a> {
    pub(crate) fn new(policy: ComparisonPolicy) -> Self {
        Self {
            policy,
            keys: HashMap::new(),
            ignore_whitespace_keys: HashMap::new(),
        }
    }

    pub(crate) fn lines(&mut self, contents: Vec<&'a str>) -> Lines<'a> {
        let mut keys = Vec::with_capacity(contents.len());
        let mut ignore_whitespace_keys = Vec::with_capacity(contents.len());
        let mut non_space_chars = Vec::with_capacity(contents.len());
        for &content in &contents {
            let ignore_whitespace_key =
                intern(&mut self.ignore_whitespace_keys, remove_whitespace(content));
            let key = match self.policy {
                ComparisonPolicy::Default => intern(&mut self.keys, Cow::Borrowed(content)),
                ComparisonPolicy::TrimWhitespaces => {
                    intern(&mut self.keys, Cow::Borrowed(strip_whitespace_str(content)))
                }
                ComparisonPolicy::IgnoreWhitespaces => ignore_whitespace_key,
            };
            keys.push(key);
            ignore_whitespace_keys.push(ignore_whitespace_key);
            non_space_chars.push(count_non_space_chars(content));
        }
        Lines {
            contents,
            keys,
            ignore_whitespace_keys,
            non_space_chars,
        }
    }
}

fn slice_or_empty(values: &[u32], range: std::ops::Range<usize>) -> &[u32] {
    values.get(range).unwrap_or(&[])
}

struct MatchGapInput<'a> {
    lines1: &'a [u32],
    lines2: &'a [u32],
    range: DiffRange,
    cancel: &'a dyn CancellationChecker,
}

fn match_gap(
    builder: &mut ChangeBuilder<'_>,
    input: MatchGapInput<'_>,
) -> Result<(), ComparisonError> {
    let expanded = expand(ExpandInput {
        first: input.lines1,
        second: input.lines2,
        range: input.range,
    });
    let inner = diff(
        slice_or_empty(input.lines1, expanded.start1..expanded.end1),
        slice_or_empty(input.lines2, expanded.start2..expanded.end2),
        input.cancel,
    )?;
    builder.mark_equal_ranges(DiffRange::new(
        input.range.start1,
        expanded.start1,
        input.range.start2,
        expanded.start2,
    ));
    for unchanged in inner.unchanged() {
        builder.mark_equal(
            expanded.start1 + unchanged.start1,
            expanded.start2 + unchanged.start2,
            unchanged.end1 - unchanged.start1,
        );
    }
    builder.mark_equal_ranges(DiffRange::new(
        expanded.end1,
        input.range.end1,
        expanded.end2,
        input.range.end2,
    ));
    Ok(())
}

struct SmartCorrectInput<'a> {
    indices1: &'a [usize],
    indices2: &'a [usize],
    lines1: &'a [u32],
    lines2: &'a [u32],
    changes: &'a FairDiff,
    cancel: &'a dyn CancellationChecker,
}

struct SmartCorrectPositions {
    last1: usize,
    last2: usize,
}

struct SmartCorrectOneInput<'a> {
    input: &'a SmartCorrectInput<'a>,
    positions: &'a mut SmartCorrectPositions,
    unchanged: &'a DiffRange,
}

fn smart_correct_one(
    builder: &mut ChangeBuilder<'_>,
    step: SmartCorrectOneInput<'_>,
) -> Result<(), ComparisonError> {
    let input = step.input;
    let unchanged = step.unchanged;
    if unchanged.end1 < unchanged.start1 || unchanged.end2 < unchanged.start2 {
        return Ok(());
    }
    let count = (unchanged.end1 - unchanged.start1).min(unchanged.end2 - unchanged.start2);
    for offset in 0..count {
        let (Some(&big1), Some(&big2)) = (
            unchanged
                .start1
                .checked_add(offset)
                .and_then(|index| input.indices1.get(index)),
            unchanged
                .start2
                .checked_add(offset)
                .and_then(|index| input.indices2.get(index)),
        ) else {
            break;
        };
        match_gap(
            builder,
            MatchGapInput {
                lines1: input.lines1,
                lines2: input.lines2,
                range: DiffRange::new(step.positions.last1, big1, step.positions.last2, big2),
                cancel: input.cancel,
            },
        )?;
        builder.mark_equal_ranges(DiffRange::new(big1, big1 + 1, big2, big2 + 1));
        step.positions.last1 = big1 + 1;
        step.positions.last2 = big2 + 1;
    }
    Ok(())
}

fn smart_correct(input: SmartCorrectInput<'_>) -> Result<FairDiff, ComparisonError> {
    let mut builder = ChangeBuilder::new(input.lines1.len(), input.lines2.len());
    let mut positions = SmartCorrectPositions { last1: 0, last2: 0 };
    for unchanged in input.changes.unchanged() {
        smart_correct_one(
            &mut builder,
            SmartCorrectOneInput {
                input: &input,
                positions: &mut positions,
                unchanged: &unchanged,
            },
        )?;
    }
    match_gap(
        &mut builder,
        MatchGapInput {
            lines1: input.lines1,
            lines2: input.lines2,
            range: DiffRange::new(
                positions.last1,
                input.lines1.len(),
                positions.last2,
                input.lines2.len(),
            ),
            cancel: input.cancel,
        },
    )?;
    Ok(builder.finish())
}

fn big_line_indices(non_space_chars: &[usize]) -> Vec<usize> {
    non_space_chars
        .iter()
        .enumerate()
        .filter(|(_, count)| **count > UNIMPORTANT_LINE_CHAR_COUNT)
        .map(|(index, _)| index)
        .collect()
}

struct CompareSmartInput<'a> {
    keys1: &'a [u32],
    non_space_chars1: &'a [usize],
    keys2: &'a [u32],
    non_space_chars2: &'a [usize],
    cancel: &'a dyn CancellationChecker,
}

fn compare_smart(input: CompareSmartInput<'_>) -> Result<FairDiff, ComparisonError> {
    let big_indices1 = big_line_indices(input.non_space_chars1);
    let big_indices2 = big_line_indices(input.non_space_chars2);
    let big_keys1: Vec<u32> = big_indices1
        .iter()
        .filter_map(|&index| input.keys1.get(index).copied())
        .collect();
    let big_keys2: Vec<u32> = big_indices2
        .iter()
        .filter_map(|&index| input.keys2.get(index).copied())
        .collect();
    let changes = diff(&big_keys1, &big_keys2, input.cancel)?;
    smart_correct(SmartCorrectInput {
        indices1: &big_indices1,
        indices2: &big_indices2,
        lines1: input.keys1,
        lines2: input.keys2,
        changes: &changes,
        cancel: input.cancel,
    })
}

fn next_combination(indices: &mut [usize], universe: usize) -> bool {
    let size = indices.len();
    let offset = universe.saturating_sub(size);
    let Some(pivot) = (0..size).rev().find(|&position| {
        indices
            .get(position)
            .is_some_and(|&value| value != position + offset)
    }) else {
        return false;
    };
    let Some(current) = indices.get(pivot).copied() else {
        return false;
    };
    if let Some(slot) = indices.get_mut(pivot) {
        *slot = current + 1;
    }
    for position in pivot + 1..size {
        let Some(previous) = position
            .checked_sub(1)
            .and_then(|index| indices.get(index).copied())
        else {
            break;
        };
        if let Some(slot) = indices.get_mut(position) {
            *slot = previous + 1;
        }
    }
    true
}

fn combinations_in_lexicographic_order(universe: usize, size: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    if size > universe {
        return result;
    }
    let mut indices: Vec<usize> = (0..size).collect();
    result.push(indices.clone());
    while next_combination(&mut indices, universe) {
        result.push(indices.clone());
    }
    result
}

struct AlignmentInput<'a> {
    subset1: &'a [usize],
    subset2: &'a [usize],
    keys1: &'a [u32],
    keys2: &'a [u32],
}

struct SecondStepCorrector<'a> {
    lines1: &'a Lines<'a>,
    lines2: &'a Lines<'a>,
    builder: ChangeBuilder<'a>,
    sample: Option<u32>,
    last1: usize,
    last2: usize,
}

impl<'a> SecondStepCorrector<'a> {
    fn flush(&mut self, end1: usize, end2: usize) {
        let Some(sample) = self.sample else {
            return;
        };
        let start1 = self.last1.max(self.builder.index1());
        let start2 = self.last2.max(self.builder.index2());
        let mut matching1 = Vec::new();
        let mut matching2 = Vec::new();
        for index in start1..end1 {
            if self
                .lines1
                .ignore_whitespace_keys
                .get(index)
                .copied()
                .is_some_and(|key| key == sample)
            {
                matching1.push(index);
                self.last1 = index + 1;
            }
        }
        for index in start2..end2 {
            if self
                .lines2
                .ignore_whitespace_keys
                .get(index)
                .copied()
                .is_some_and(|key| key == sample)
            {
                matching2.push(index);
                self.last2 = index + 1;
            }
        }
        debug_assert!(!matching1.is_empty() && !matching2.is_empty());
        self.align(&matching1, &matching2);
        self.sample = None;
    }

    fn best_alignment(input: AlignmentInput<'_>) -> Vec<usize> {
        let AlignmentInput {
            subset1,
            subset2,
            keys1,
            keys2,
        } = input;
        let size = subset1.len();
        let mut best_combination: Vec<usize> = (0..size).collect();
        let mut best_weight = 0;
        for combination in combinations_in_lexicographic_order(subset2.len(), size) {
            let weight = subset1
                .iter()
                .zip(combination.iter())
                .filter(|pair| {
                    let (&line_index1, &position2) = *pair;
                    let value1 = keys1.get(line_index1).copied();
                    let value2 = subset2
                        .get(position2)
                        .and_then(|&line_index2| keys2.get(line_index2))
                        .copied();
                    value1.is_some() && value1 == value2
                })
                .count();
            if weight > best_weight {
                best_weight = weight;
                best_combination = combination;
            }
        }
        best_combination
    }

    fn mark_if_equal(&mut self, index1: usize, index2: usize) {
        let equal = match (
            self.lines1.keys.get(index1).copied(),
            self.lines2.keys.get(index2).copied(),
        ) {
            (Some(left), Some(right)) => left == right,
            _ => false,
        };
        if equal {
            self.builder.mark_equal(index1, index2, 1);
        }
    }

    fn align_mapped(&mut self, subset1: &[usize], subset2: &[usize], swap: bool) {
        let (first_subset, second_subset, keys1, keys2) = if swap {
            (subset2, subset1, &self.lines2.keys, &self.lines1.keys)
        } else {
            (subset1, subset2, &self.lines1.keys, &self.lines2.keys)
        };
        let mapping = Self::best_alignment(AlignmentInput {
            subset1: first_subset,
            subset2: second_subset,
            keys1,
            keys2,
        });
        for (first_index, mapped) in first_subset.iter().zip(mapping.iter()) {
            let Some(&second_index) = second_subset.get(*mapped) else {
                continue;
            };
            if swap {
                self.mark_if_equal(second_index, *first_index);
            } else {
                self.mark_if_equal(*first_index, second_index);
            }
        }
    }

    fn align(&mut self, subset1: &[usize], subset2: &[usize]) {
        let size = subset1.len().max(subset2.len());
        if size > MAX_ALIGNMENT_SIZE || subset1.len() == subset2.len() {
            for (&first, &second) in subset1.iter().zip(subset2.iter()) {
                self.mark_if_equal(first, second);
            }
            return;
        }
        self.align_mapped(subset1, subset2, subset1.len() >= subset2.len());
    }

    fn advance_apply(&mut self, index1: usize, index2: usize, sample: u32) {
        self.flush(index1, index2);
        let left_key = self.lines1.keys.get(index1).copied();
        let right_key = self.lines2.keys.get(index2).copied();
        match (left_key, right_key) {
            (Some(left), Some(right)) if left == right => {
                self.builder.mark_equal(index1, index2, 1);
            }
            (Some(_), Some(_)) => {
                self.sample = Some(sample);
            }
            _ => {}
        }
    }

    fn advance_one(&mut self, unchanged: &DiffRange, offset: usize) -> bool {
        let Some(index1) = unchanged.start1.checked_add(offset) else {
            return false;
        };
        let Some(index2) = unchanged.start2.checked_add(offset) else {
            return false;
        };
        let Some(sample) = self.lines1.ignore_whitespace_keys.get(index1).copied() else {
            return false;
        };
        if self.sample.is_some() && self.sample == Some(sample) {
            return true;
        }
        self.advance_apply(index1, index2, sample);
        true
    }

    fn advance_unchanged(&mut self, unchanged: &DiffRange) {
        if unchanged.end1 < unchanged.start1 || unchanged.end2 < unchanged.start2 {
            return;
        }
        let count = (unchanged.end1 - unchanged.start1).min(unchanged.end2 - unchanged.start2);
        for offset in 0..count {
            if !self.advance_one(unchanged, offset) {
                break;
            }
        }
    }
}

pub(crate) fn correct_second_step<'a>(
    lines1: &'a Lines<'a>,
    lines2: &'a Lines<'a>,
    changes: &FairDiff,
) -> FairDiff {
    let mut corrector = SecondStepCorrector {
        lines1,
        lines2,
        builder: ChangeBuilder::expanding(
            lines1.keys.len(),
            lines2.keys.len(),
            &lines1.keys,
            &lines2.keys,
        ),
        sample: None,
        last1: 0,
        last2: 0,
    };
    for unchanged in changes.unchanged() {
        corrector.advance_unchanged(&unchanged);
    }
    corrector.flush(changes.length1, changes.length2);
    corrector.builder.finish()
}

fn expand_ranges(keys1: &[u32], keys2: &[u32], changes: &FairDiff) -> FairDiff {
    let mut expanded_changes = Vec::new();
    for change in &changes.changes {
        let expanded = expand(ExpandInput {
            first: keys1,
            second: keys2,
            range: *change,
        });
        if !expanded.is_empty() {
            expanded_changes.push(expanded);
        }
    }
    FairDiff::new(expanded_changes, keys1.len(), keys2.len())
}

pub(crate) struct TwoWayInput<'a> {
    pub(crate) lines1: &'a Lines<'a>,
    pub(crate) lines2: &'a Lines<'a>,
    pub(crate) policy: ComparisonPolicy,
    pub(crate) cancel: &'a dyn CancellationChecker,
}

pub(crate) fn compare_lines_two_way(input: TwoWayInput<'_>) -> Result<FairDiff, ComparisonError> {
    let TwoWayInput {
        lines1,
        lines2,
        policy,
        cancel,
    } = input;
    let changes = compare_smart(CompareSmartInput {
        keys1: &lines1.ignore_whitespace_keys,
        non_space_chars1: &lines1.non_space_chars,
        keys2: &lines2.ignore_whitespace_keys,
        non_space_chars2: &lines2.non_space_chars,
        cancel,
    })?;
    let changes = optimize_line_chunks(OptimizeLineInput {
        keys1: &lines1.keys,
        keys2: &lines2.keys,
        non_space1: &lines1.non_space_chars,
        non_space2: &lines2.non_space_chars,
        iterable: &changes,
    });
    if policy == ComparisonPolicy::IgnoreWhitespaces {
        return Ok(expand_ranges(&lines1.keys, &lines2.keys, &changes));
    }
    Ok(correct_second_step(lines1, lines2, &changes))
}

fn compare_against_base<'a>(
    base: &'a Lines<'a>,
    other: &'a Lines<'a>,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let changes = compare_smart(CompareSmartInput {
        keys1: &base.ignore_whitespace_keys,
        non_space_chars1: &base.non_space_chars,
        keys2: &other.ignore_whitespace_keys,
        non_space_chars2: &other.non_space_chars,
        cancel,
    })?;
    let changes = optimize_line_chunks(OptimizeLineInput {
        keys1: &base.keys,
        keys2: &other.keys,
        non_space1: &base.non_space_chars,
        non_space2: &other.non_space_chars,
        iterable: &changes,
    });
    Ok(correct_second_step(base, other, &changes))
}

pub(crate) fn compare_lines_three_way_ranges<'a>(
    left: &'a Lines<'a>,
    base: &'a Lines<'a>,
    right: &'a Lines<'a>,
    policy: ComparisonPolicy,
    keep_ignored_changes: bool,
    cancel: &dyn CancellationChecker,
) -> Result<Vec<MergeRange>, ComparisonError> {
    let base_to_left = compare_against_base(base, left, cancel)?;
    let base_to_right = compare_against_base(base, right, cancel)?;
    let true_equality = if keep_ignored_changes && policy != ComparisonPolicy::Default {
        Some(TrueEquality {
            left: &left.contents,
            base: &base.contents,
            right: &right.contents,
        })
    } else {
        None
    };
    Ok(build_merge(&base_to_left, &base_to_right, true_equality))
}
