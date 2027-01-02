use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use crate::chunk_optimizer::{
    LineChunkOptimizationInput, UNIMPORTANT_LINE_CHAR_COUNT, optimize_line_chunks,
};
use crate::diff::{ChangeBuilder, FairDiff, diff, expand};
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

struct MatchGapInput<'a, 'b> {
    builder: &'a mut ChangeBuilder<'b>,
    lines1: &'a [u32],
    lines2: &'a [u32],
    range: DiffRange,
    cancel: &'a dyn CancellationChecker,
}

fn match_gap(input: MatchGapInput<'_, '_>) -> Result<(), ComparisonError> {
    let MatchGapInput {
        builder,
        lines1,
        lines2,
        range,
        cancel,
    } = input;
    let expanded = expand(lines1, lines2, &range);
    let (Some(slice1), Some(slice2)) = (
        lines1.get(expanded.start1..expanded.end1),
        lines2.get(expanded.start2..expanded.end2),
    ) else {
        return Ok(());
    };
    let inner = diff(slice1, slice2, cancel)?;
    builder.mark_equal_ranges(DiffRange::new(
        range.start1,
        expanded.start1,
        range.start2,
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
        range.end1,
        expanded.end2,
        range.end2,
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

fn smart_correct(input: SmartCorrectInput<'_>) -> Result<FairDiff, ComparisonError> {
    let SmartCorrectInput {
        indices1,
        indices2,
        lines1,
        lines2,
        changes,
        cancel,
    } = input;
    let mut builder = ChangeBuilder::new(lines1.len(), lines2.len());
    let mut last1 = 0;
    let mut last2 = 0;
    for unchanged in changes.unchanged() {
        let (Some(slice1), Some(slice2)) = (
            indices1.get(unchanged.start1..unchanged.end1),
            indices2.get(unchanged.start2..unchanged.end2),
        ) else {
            continue;
        };
        for (&big1, &big2) in slice1.iter().zip(slice2) {
            match_gap(MatchGapInput {
                builder: &mut builder,
                lines1,
                lines2,
                range: DiffRange::new(last1, big1, last2, big2),
                cancel,
            })?;
            builder.mark_equal_ranges(DiffRange::new(big1, big1 + 1, big2, big2 + 1));
            last1 = big1 + 1;
            last2 = big2 + 1;
        }
    }
    match_gap(MatchGapInput {
        builder: &mut builder,
        lines1,
        lines2,
        range: DiffRange::new(last1, lines1.len(), last2, lines2.len()),
        cancel,
    })?;
    Ok(builder.finish())
}

fn big_lines(non_space_chars: &[usize], keys: &[u32]) -> (Vec<usize>, Vec<u32>) {
    let mut indices = Vec::new();
    let mut big_keys = Vec::new();
    for (index, (&count, &key)) in non_space_chars.iter().zip(keys).enumerate() {
        if count > UNIMPORTANT_LINE_CHAR_COUNT {
            indices.push(index);
            big_keys.push(key);
        }
    }
    (indices, big_keys)
}

fn compare_smart(
    lines1: &Lines<'_>,
    lines2: &Lines<'_>,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let (big_indices1, big_keys1) =
        big_lines(&lines1.non_space_chars, &lines1.ignore_whitespace_keys);
    let (big_indices2, big_keys2) =
        big_lines(&lines2.non_space_chars, &lines2.ignore_whitespace_keys);
    let changes = diff(&big_keys1, &big_keys2, cancel)?;
    smart_correct(SmartCorrectInput {
        indices1: &big_indices1,
        indices2: &big_indices2,
        lines1: &lines1.ignore_whitespace_keys,
        lines2: &lines2.ignore_whitespace_keys,
        changes: &changes,
        cancel,
    })
}

fn combinations_in_lexicographic_order(universe: usize, size: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    if size > universe {
        return result;
    }
    let mut indices: Vec<usize> = (0..size).collect();
    result.push(indices.clone());
    loop {
        let Some(pivot) = indices
            .iter()
            .enumerate()
            .rev()
            .find(|&(position, value)| *value != position + universe - size)
            .map(|(position, _)| position)
        else {
            return result;
        };
        let Some(value) = indices.get_mut(pivot) else {
            return result;
        };
        *value += 1;
        let mut next = *value;
        for slot in indices.iter_mut().skip(pivot + 1) {
            next += 1;
            *slot = next;
        }
        result.push(indices.clone());
    }
}

fn matching_indices(keys: &[u32], range: Range<usize>, sample: u32) -> Vec<usize> {
    let mut matching = Vec::new();
    for index in range {
        let Some(&key) = keys.get(index) else {
            continue;
        };
        if key == sample {
            matching.push(index);
        }
    }
    matching
}

struct AlignmentCandidates<'a> {
    smaller: &'a [usize],
    larger: &'a [usize],
    smaller_keys: &'a [u32],
    larger_keys: &'a [u32],
}

impl AlignmentCandidates<'_> {
    fn weight(&self, combination: &[usize]) -> usize {
        self.smaller
            .iter()
            .zip(combination)
            .filter(|&(line, candidate)| self.keys_equal(*line, *candidate))
            .count()
    }

    fn keys_equal(&self, line: usize, candidate: usize) -> bool {
        let Some(line2) = self.larger.get(candidate).copied() else {
            return false;
        };
        let Some(key1) = self.smaller_keys.get(line).copied() else {
            return false;
        };
        let Some(key2) = self.larger_keys.get(line2).copied() else {
            return false;
        };
        key1 == key2
    }
}

fn best_alignment(input: &AlignmentCandidates<'_>) -> Vec<usize> {
    let size = input.smaller.len();
    let mut best_combination: Vec<usize> = (0..size).collect();
    let mut best_weight = 0;
    for combination in combinations_in_lexicographic_order(input.larger.len(), size) {
        let weight = input.weight(&combination);
        if weight > best_weight {
            best_weight = weight;
            best_combination = combination;
        }
    }
    best_combination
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
        let matching1 = matching_indices(&self.lines1.ignore_whitespace_keys, start1..end1, sample);
        let matching2 = matching_indices(&self.lines2.ignore_whitespace_keys, start2..end2, sample);
        if let Some(&last) = matching1.last() {
            self.last1 = last + 1;
        }
        if let Some(&last) = matching2.last() {
            self.last2 = last + 1;
        }
        debug_assert!(!matching1.is_empty() && !matching2.is_empty());
        self.align(&matching1, &matching2);
        self.sample = None;
    }

    fn process_unchanged(&mut self, index1: usize, index2: usize) {
        let (Some(&ignore_key), Some(&key1), Some(&key2)) = (
            self.lines1.ignore_whitespace_keys.get(index1),
            self.lines1.keys.get(index1),
            self.lines2.keys.get(index2),
        ) else {
            return;
        };
        if self.sample.is_none() || self.sample != Some(ignore_key) {
            self.flush(index1, index2);
            if key1 == key2 {
                self.builder.mark_equal(index1, index2, 1);
            } else {
                self.sample = Some(ignore_key);
            }
        }
    }

    fn mark_if_equal(&mut self, index1: usize, index2: usize) {
        let (Some(&key1), Some(&key2)) =
            (self.lines1.keys.get(index1), self.lines2.keys.get(index2))
        else {
            return;
        };
        if key1 == key2 {
            self.builder.mark_equal(index1, index2, 1);
        }
    }

    fn mark_paired(&mut self, subset1: &[usize], subset2: &[usize]) {
        for (&index1, &index2) in subset1.iter().zip(subset2) {
            self.mark_if_equal(index1, index2);
        }
    }

    fn mark_mapped_from_first(&mut self, subset1: &[usize], subset2: &[usize], mapping: &[usize]) {
        for (&index1, &mapped) in subset1.iter().zip(mapping) {
            let Some(&index2) = subset2.get(mapped) else {
                continue;
            };
            self.mark_if_equal(index1, index2);
        }
    }

    fn mark_mapped_from_second(&mut self, subset1: &[usize], subset2: &[usize], mapping: &[usize]) {
        for (&index2, &mapped) in subset2.iter().zip(mapping) {
            let Some(&index1) = subset1.get(mapped) else {
                continue;
            };
            self.mark_if_equal(index1, index2);
        }
    }

    fn align(&mut self, subset1: &[usize], subset2: &[usize]) {
        let size = subset1.len().max(subset2.len());
        if size > MAX_ALIGNMENT_SIZE || subset1.len() == subset2.len() {
            self.mark_paired(subset1, subset2);
            return;
        }
        if subset1.len() < subset2.len() {
            let mapping = best_alignment(&AlignmentCandidates {
                smaller: subset1,
                larger: subset2,
                smaller_keys: &self.lines1.keys,
                larger_keys: &self.lines2.keys,
            });
            self.mark_mapped_from_first(subset1, subset2, &mapping);
        } else {
            let mapping = best_alignment(&AlignmentCandidates {
                smaller: subset2,
                larger: subset1,
                smaller_keys: &self.lines2.keys,
                larger_keys: &self.lines1.keys,
            });
            self.mark_mapped_from_second(subset1, subset2, &mapping);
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
        for offset in 0..unchanged.end1.saturating_sub(unchanged.start1) {
            let index1 = unchanged.start1 + offset;
            let index2 = unchanged.start2 + offset;
            corrector.process_unchanged(index1, index2);
        }
    }
    corrector.flush(changes.length1, changes.length2);
    corrector.builder.finish()
}

fn expand_ranges(keys1: &[u32], keys2: &[u32], changes: &FairDiff) -> FairDiff {
    let mut expanded_changes = Vec::new();
    for change in &changes.changes {
        let expanded = expand(keys1, keys2, change);
        if !expanded.is_empty() {
            expanded_changes.push(expanded);
        }
    }
    FairDiff::new(expanded_changes, keys1.len(), keys2.len())
}

pub(crate) struct TwoWayLinesInput<'a> {
    pub(crate) lines1: &'a Lines<'a>,
    pub(crate) lines2: &'a Lines<'a>,
    pub(crate) policy: ComparisonPolicy,
    pub(crate) cancel: &'a dyn CancellationChecker,
}

pub(crate) fn compare_lines_two_way(
    input: &TwoWayLinesInput<'_>,
) -> Result<FairDiff, ComparisonError> {
    let changes = compare_smart(input.lines1, input.lines2, input.cancel)?;
    let changes = optimize_line_chunks(&LineChunkOptimizationInput {
        keys1: &input.lines1.keys,
        keys2: &input.lines2.keys,
        non_space1: &input.lines1.non_space_chars,
        non_space2: &input.lines2.non_space_chars,
        iterable: &changes,
    });
    if input.policy == ComparisonPolicy::IgnoreWhitespaces {
        return Ok(expand_ranges(
            &input.lines1.keys,
            &input.lines2.keys,
            &changes,
        ));
    }
    Ok(correct_second_step(input.lines1, input.lines2, &changes))
}

fn compare_against_base<'a>(
    base: &'a Lines<'a>,
    other: &'a Lines<'a>,
    cancel: &dyn CancellationChecker,
) -> Result<FairDiff, ComparisonError> {
    let changes = compare_smart(base, other, cancel)?;
    let changes = optimize_line_chunks(&LineChunkOptimizationInput {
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
