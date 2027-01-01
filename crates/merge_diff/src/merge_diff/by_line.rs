use std::borrow::Cow;
use std::collections::HashMap;

use crate::chunk_optimizer::{UNIMPORTANT_LINE_CHAR_COUNT, optimize_line_chunks};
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
    let MatchGapInput {
        lines1,
        lines2,
        range,
        cancel,
    } = input;
    let expanded = expand(crate::diff::ExpandInput {
        sequence1: lines1,
        sequence2: lines2,
        start1: range.start1,
        start2: range.start2,
        end1: range.end1,
        end2: range.end2,
    });
    let Some(left) = lines1.get(expanded.start1..expanded.end1) else {
        builder.mark_equal_ranges(DiffRange::new(
            range.start1,
            expanded.start1,
            range.start2,
            expanded.start2,
        ));
        builder.mark_equal_ranges(DiffRange::new(
            expanded.end1,
            range.end1,
            expanded.end2,
            range.end2,
        ));
        return Ok(());
    };
    let Some(right) = lines2.get(expanded.start2..expanded.end2) else {
        builder.mark_equal_ranges(DiffRange::new(
            range.start1,
            expanded.start1,
            range.start2,
            expanded.start2,
        ));
        builder.mark_equal_ranges(DiffRange::new(
            expanded.end1,
            range.end1,
            expanded.end2,
            range.end2,
        ));
        return Ok(());
    };
    let inner = diff(left, right, cancel)?;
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
        for offset in 0..unchanged.end1 - unchanged.start1 {
            let Some(&big1) = indices1.get(unchanged.start1 + offset) else {
                continue;
            };
            let Some(&big2) = indices2.get(unchanged.start2 + offset) else {
                continue;
            };
            match_gap(
                &mut builder,
                MatchGapInput {
                    lines1,
                    lines2,
                    range: DiffRange::new(last1, big1, last2, big2),
                    cancel,
                },
            )?;
            builder.mark_equal_ranges(DiffRange::new(big1, big1 + 1, big2, big2 + 1));
            last1 = big1 + 1;
            last2 = big2 + 1;
        }
    }
    match_gap(
        &mut builder,
        MatchGapInput {
            lines1,
            lines2,
            range: DiffRange::new(last1, lines1.len(), last2, lines2.len()),
            cancel,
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

struct SmartCompareInput<'a> {
    keys1: &'a [u32],
    non_space_chars1: &'a [usize],
    keys2: &'a [u32],
    non_space_chars2: &'a [usize],
    cancel: &'a dyn CancellationChecker,
}

fn compare_smart(input: SmartCompareInput<'_>) -> Result<FairDiff, ComparisonError> {
    let SmartCompareInput {
        keys1,
        non_space_chars1,
        keys2,
        non_space_chars2,
        cancel,
    } = input;
    let big_indices1 = big_line_indices(non_space_chars1);
    let big_indices2 = big_line_indices(non_space_chars2);
    let big_keys1: Vec<u32> = big_indices1
        .iter()
        .filter_map(|&index| keys1.get(index).copied())
        .collect();
    let big_keys2: Vec<u32> = big_indices2
        .iter()
        .filter_map(|&index| keys2.get(index).copied())
        .collect();
    let changes = diff(&big_keys1, &big_keys2, cancel)?;
    smart_correct(SmartCorrectInput {
        indices1: &big_indices1,
        indices2: &big_indices2,
        lines1: keys1,
        lines2: keys2,
        changes: &changes,
        cancel,
    })
}

fn next_combination(indices: &mut [usize], universe: usize) -> bool {
    let size = indices.len();
    let Some(pivot) = (0..size).rev().find(|&position| {
        indices
            .get(position)
            .is_some_and(|&index| index != position + universe - size)
    }) else {
        return false;
    };
    let Some(pivot_value) = indices.get(pivot).copied() else {
        return false;
    };
    let Some(pivot_slot) = indices.get_mut(pivot) else {
        return false;
    };
    *pivot_slot = pivot_value + 1;
    for position in pivot + 1..size {
        let Some(previous) = indices.get(position - 1).copied() else {
            return false;
        };
        let Some(slot) = indices.get_mut(position) else {
            return false;
        };
        *slot = previous + 1;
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
                .is_some_and(|&key| key == sample)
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
                .is_some_and(|&key| key == sample)
            {
                matching2.push(index);
                self.last2 = index + 1;
            }
        }
        debug_assert!(!matching1.is_empty() && !matching2.is_empty());
        self.align(&matching1, &matching2);
        self.sample = None;
    }

    fn best_alignment(&self, subset1: &[usize], subset2: &[usize], reverse: bool) -> Vec<usize> {
        let (keys1, keys2) = if reverse {
            (&self.lines2.keys[..], &self.lines1.keys[..])
        } else {
            (&self.lines1.keys[..], &self.lines2.keys[..])
        };
        let size = subset1.len();
        let mut best_combination: Vec<usize> = (0..size).collect();
        let mut best_weight = 0;
        for combination in combinations_in_lexicographic_order(subset2.len(), size) {
            let weight = (0..size)
                .filter(|&index| {
                    let Some(&left_index) = subset1.get(index) else {
                        return false;
                    };
                    let Some(&combination_index) = combination.get(index) else {
                        return false;
                    };
                    let Some(&right_index) = subset2.get(combination_index) else {
                        return false;
                    };
                    matches!(
                        (keys1.get(left_index), keys2.get(right_index)),
                        (Some(left), Some(right)) if left == right
                    )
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
        let Some(left) = self.lines1.keys.get(index1) else {
            return;
        };
        let Some(right) = self.lines2.keys.get(index2) else {
            return;
        };
        if left == right {
            self.builder.mark_equal(index1, index2, 1);
        }
    }

    fn align_pair(&mut self, left: Option<&usize>, right: Option<&usize>) {
        if let (Some(&left), Some(&right)) = (left, right) {
            self.mark_if_equal(left, right);
        }
    }

    fn align_mapped(&mut self, subset1: &[usize], subset2: &[usize], reverse: bool) {
        let (source, target, mapping) = if reverse {
            (
                subset2,
                subset1,
                self.best_alignment(subset2, subset1, true),
            )
        } else {
            (
                subset1,
                subset2,
                self.best_alignment(subset1, subset2, false),
            )
        };
        for index in 0..source.len() {
            let mapped = mapping.get(index).copied();
            if reverse {
                self.align_pair(mapped.and_then(|m| target.get(m)), source.get(index));
            } else {
                self.align_pair(source.get(index), mapped.and_then(|m| target.get(m)));
            }
        }
    }

    fn align(&mut self, subset1: &[usize], subset2: &[usize]) {
        let size = subset1.len().max(subset2.len());
        if size > MAX_ALIGNMENT_SIZE || subset1.len() == subset2.len() {
            for index in 0..subset1.len().min(subset2.len()) {
                self.align_pair(subset1.get(index), subset2.get(index));
            }
            return;
        }
        self.align_mapped(subset1, subset2, subset1.len() > subset2.len());
    }
}

impl<'a> SecondStepCorrector<'a> {
    fn handle_unchanged(&mut self, index1: usize, index2: usize) {
        let Some(&ignore_whitespace_key) = self.lines1.ignore_whitespace_keys.get(index1) else {
            self.flush(index1, index2);
            return;
        };
        if self.sample.is_some() && self.sample == Some(ignore_whitespace_key) {
            return;
        }
        self.flush(index1, index2);
        let left = self.lines1.keys.get(index1);
        let right = self.lines2.keys.get(index2);
        if matches!((left, right), (Some(left), Some(right)) if left == right) {
            self.builder.mark_equal(index1, index2, 1);
        } else {
            self.sample = Some(ignore_whitespace_key);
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
        for offset in 0..unchanged.end1 - unchanged.start1 {
            corrector.handle_unchanged(unchanged.start1 + offset, unchanged.start2 + offset);
        }
    }
    corrector.flush(changes.length1, changes.length2);
    corrector.builder.finish()
}

fn expand_ranges(keys1: &[u32], keys2: &[u32], changes: &FairDiff) -> FairDiff {
    let mut expanded_changes = Vec::new();
    for change in &changes.changes {
        let expanded = expand(crate::diff::ExpandInput {
            sequence1: keys1,
            sequence2: keys2,
            start1: change.start1,
            start2: change.start2,
            end1: change.end1,
            end2: change.end2,
        });
        if !expanded.is_empty() {
            expanded_changes.push(expanded);
        }
    }
    FairDiff::new(expanded_changes, keys1.len(), keys2.len())
}

pub(crate) struct TwoWayCompareInput<'a> {
    pub(crate) lines1: &'a Lines<'a>,
    pub(crate) lines2: &'a Lines<'a>,
    pub(crate) policy: ComparisonPolicy,
    pub(crate) cancel: &'a dyn CancellationChecker,
}

pub(crate) fn compare_lines_two_way(
    input: TwoWayCompareInput<'_>,
) -> Result<FairDiff, ComparisonError> {
    let TwoWayCompareInput {
        lines1,
        lines2,
        policy,
        cancel,
    } = input;
    let changes = compare_smart(SmartCompareInput {
        keys1: &lines1.ignore_whitespace_keys,
        non_space_chars1: &lines1.non_space_chars,
        keys2: &lines2.ignore_whitespace_keys,
        non_space_chars2: &lines2.non_space_chars,
        cancel,
    })?;
    let changes = optimize_line_chunks(crate::chunk_optimizer::LineChunkOptimizeInput {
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
    let changes = compare_smart(SmartCompareInput {
        keys1: &base.ignore_whitespace_keys,
        non_space_chars1: &base.non_space_chars,
        keys2: &other.ignore_whitespace_keys,
        non_space_chars2: &other.non_space_chars,
        cancel,
    })?;
    let changes = optimize_line_chunks(crate::chunk_optimizer::LineChunkOptimizeInput {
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
