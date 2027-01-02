use std::ops::Range;

use crate::by_word::InlineChunk;
use crate::diff::FairDiff;
use crate::range::DiffRange;
use crate::text::is_space_enter_or_tab;

pub(crate) const UNIMPORTANT_LINE_CHAR_COUNT: usize = 3;

pub(crate) struct SequencePair<'a> {
    pub(crate) data1: &'a [u32],
    pub(crate) data2: &'a [u32],
}

impl SequencePair<'_> {
    fn expand_forward(&self, left: Range<usize>, right: Range<usize>) -> usize {
        let old_start = left.start;
        let mut left_start = left.start;
        let mut right_start = right.start;
        while left_start < left.end && right_start < right.end {
            let Some(&value1) = self.data1.get(left_start) else {
                break;
            };
            let Some(&value2) = self.data2.get(right_start) else {
                break;
            };
            if value1 != value2 {
                break;
            }
            left_start += 1;
            right_start += 1;
        }
        left_start - old_start
    }

    fn expand_backward(&self, left: Range<usize>, right: Range<usize>) -> usize {
        let old_end = left.end;
        let mut left_end = left.end;
        let mut right_end = right.end;
        while left.start < left_end && right.start < right_end {
            let Some(&value1) = self.data1.get(left_end - 1) else {
                break;
            };
            let Some(&value2) = self.data2.get(right_end - 1) else {
                break;
            };
            if value1 != value2 {
                break;
            }
            left_end -= 1;
            right_end -= 1;
        }
        old_end - left_end
    }
}

fn shifted(value: usize, shift: i64) -> usize {
    (value as i64 + shift) as usize
}

#[derive(Clone, Copy)]
struct AdjacentRanges {
    first: DiffRange,
    second: DiffRange,
}

impl AdjacentRanges {
    fn count1(self) -> usize {
        self.first.end1 - self.first.start1
    }

    fn count2(self) -> usize {
        self.second.end1 - self.second.start1
    }

    fn touches(self) -> bool {
        self.first.end1 == self.second.start1 || self.first.end2 == self.second.start2
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Expansion {
    pub(crate) forward: usize,
    pub(crate) backward: usize,
}

pub(crate) struct ShiftRequest<'a> {
    pub(crate) touch_left: bool,
    pub(crate) expansion: Expansion,
    pub(crate) first: &'a DiffRange,
    pub(crate) second: &'a DiffRange,
}

fn replace_last_two(ranges: &mut Vec<DiffRange>, first: DiffRange, second: DiffRange) {
    ranges.pop();
    ranges.pop();
    ranges.push(first);
    ranges.push(second);
}

fn apply_full_overlap(
    ranges: &mut Vec<DiffRange>,
    adjacent: AdjacentRanges,
    expansion: Expansion,
) -> bool {
    if expansion.forward == adjacent.count2() {
        ranges.pop();
        ranges.pop();
        ranges.push(DiffRange::new(
            adjacent.first.start1,
            adjacent.first.end1 + adjacent.count2(),
            adjacent.first.start2,
            adjacent.first.end2 + adjacent.count2(),
        ));
        return true;
    }
    if expansion.backward == adjacent.count1() {
        ranges.pop();
        ranges.pop();
        ranges.push(DiffRange::new(
            adjacent.second.start1 - adjacent.count1(),
            adjacent.second.end1,
            adjacent.second.start2 - adjacent.count1(),
            adjacent.second.end2,
        ));
        return true;
    }
    false
}

fn apply_shift(ranges: &mut Vec<DiffRange>, adjacent: AdjacentRanges, shift: i64) {
    if shift == 0 {
        return;
    }
    replace_last_two(
        ranges,
        DiffRange::new(
            adjacent.first.start1,
            shifted(adjacent.first.end1, shift),
            adjacent.first.start2,
            shifted(adjacent.first.end2, shift),
        ),
        DiffRange::new(
            shifted(adjacent.second.start1, shift),
            adjacent.second.end1,
            shifted(adjacent.second.start2, shift),
            adjacent.second.end2,
        ),
    );
}

fn last_adjacent(ranges: &[DiffRange]) -> Option<AdjacentRanges> {
    if ranges.len() < 2 {
        return None;
    }
    let first = *ranges.get(ranges.len() - 2)?;
    let second = *ranges.last()?;
    let adjacent = AdjacentRanges { first, second };
    adjacent.touches().then_some(adjacent)
}

fn process_last_ranges(
    data: &SequencePair<'_>,
    ranges: &mut Vec<DiffRange>,
    get_shift: &impl Fn(ShiftRequest<'_>) -> i64,
) {
    loop {
        let Some(adjacent) = last_adjacent(ranges) else {
            return;
        };
        let first = adjacent.first;
        let second = adjacent.second;
        let expansion = Expansion {
            forward: data.expand_forward(
                first.end1..first.end1 + adjacent.count2(),
                first.end2..first.end2 + adjacent.count2(),
            ),
            backward: data.expand_backward(
                second.start1 - adjacent.count1()..second.start1,
                second.start2 - adjacent.count1()..second.start2,
            ),
        };
        if expansion.forward == 0 && expansion.backward == 0 {
            return;
        }
        if apply_full_overlap(ranges, adjacent, expansion) {
            continue;
        }
        let shift = get_shift(ShiftRequest {
            touch_left: first.end1 == second.start1,
            expansion,
            first: &first,
            second: &second,
        });
        apply_shift(ranges, adjacent, shift);
        return;
    }
}

pub(crate) fn optimize_chunks(
    data: &SequencePair<'_>,
    iterable: &FairDiff,
    get_shift: impl Fn(ShiftRequest<'_>) -> i64,
) -> FairDiff {
    let mut ranges: Vec<DiffRange> = Vec::new();
    for range in iterable.unchanged() {
        ranges.push(range);
        process_last_ranges(data, &mut ranges, &get_shift);
    }
    FairDiff::from_unchanged(&ranges, data.data1.len(), data.data2.len())
}

fn non_space_at(non_space: &[usize], index: i64) -> usize {
    usize::try_from(index)
        .ok()
        .and_then(|position| non_space.get(position).copied())
        .unwrap_or(usize::MAX)
}

fn find_next_unimportant_line(
    non_space: &[usize],
    offset: usize,
    count: usize,
    threshold: usize,
) -> i64 {
    for index in 0..count {
        if non_space_at(non_space, (offset + index) as i64) <= threshold {
            return index as i64;
        }
    }
    -1
}

fn find_prev_unimportant_line(
    non_space: &[usize],
    offset: i64,
    count: usize,
    threshold: usize,
) -> i64 {
    for index in 0..count {
        if non_space_at(non_space, offset - index as i64) <= threshold {
            return index as i64;
        }
    }
    -1
}

fn shift_from_boundaries(shift_forward: i64, shift_backward: i64) -> Option<i64> {
    if shift_forward == -1 && shift_backward == -1 {
        return None;
    }
    if shift_forward == 0 || shift_backward == 0 {
        return Some(0);
    }
    Some(if shift_forward != -1 {
        shift_forward
    } else {
        -shift_backward
    })
}

pub(crate) struct LineChunkOptimizationInput<'a> {
    pub(crate) keys1: &'a [u32],
    pub(crate) keys2: &'a [u32],
    pub(crate) non_space1: &'a [usize],
    pub(crate) non_space2: &'a [usize],
    pub(crate) iterable: &'a FairDiff,
}

struct UnchangedBoundaryInput<'a> {
    touch_lines: &'a [usize],
    touch_start: usize,
    expansion: Expansion,
    threshold: usize,
}

fn unchanged_boundary_shift(input: UnchangedBoundaryInput<'_>) -> Option<i64> {
    let shift_forward = find_next_unimportant_line(
        input.touch_lines,
        input.touch_start,
        input.expansion.forward + 1,
        input.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        input.touch_lines,
        input.touch_start as i64 - 1,
        input.expansion.backward + 1,
        input.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

struct ChangedBoundaryInput<'a> {
    non_touch_lines: &'a [usize],
    change_start: usize,
    change_end: usize,
    expansion: Expansion,
    threshold: usize,
}

fn changed_boundary_shift(input: ChangedBoundaryInput<'_>) -> Option<i64> {
    let shift_forward = find_next_unimportant_line(
        input.non_touch_lines,
        input.change_start,
        input.expansion.forward + 1,
        input.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        input.non_touch_lines,
        input.change_end as i64 - 1,
        input.expansion.backward + 1,
        input.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

fn line_unchanged_shift(
    input: &LineChunkOptimizationInput<'_>,
    request: &ShiftRequest<'_>,
    threshold: usize,
) -> Option<i64> {
    let touch_lines = if request.touch_left {
        input.non_space1
    } else {
        input.non_space2
    };
    let touch_start = if request.touch_left {
        request.second.start1
    } else {
        request.second.start2
    };
    unchanged_boundary_shift(UnchangedBoundaryInput {
        touch_lines,
        touch_start,
        expansion: request.expansion,
        threshold,
    })
}

fn line_changed_shift(
    input: &LineChunkOptimizationInput<'_>,
    request: &ShiftRequest<'_>,
    threshold: usize,
) -> Option<i64> {
    let non_touch_lines = if request.touch_left {
        input.non_space2
    } else {
        input.non_space1
    };
    let change_start = if request.touch_left {
        request.first.end2
    } else {
        request.first.end1
    };
    let change_end = if request.touch_left {
        request.second.start2
    } else {
        request.second.start1
    };
    changed_boundary_shift(ChangedBoundaryInput {
        non_touch_lines,
        change_start,
        change_end,
        expansion: request.expansion,
        threshold,
    })
}

pub(crate) fn optimize_line_chunks(input: &LineChunkOptimizationInput<'_>) -> FairDiff {
    let get_shift = |request: ShiftRequest<'_>| -> i64 {
        let attempts = [
            line_unchanged_shift(input, &request, 0),
            line_changed_shift(input, &request, 0),
            line_unchanged_shift(input, &request, UNIMPORTANT_LINE_CHAR_COUNT),
            line_changed_shift(input, &request, UNIMPORTANT_LINE_CHAR_COUNT),
        ];
        attempts.into_iter().flatten().next().unwrap_or(0)
    };
    optimize_chunks(
        &SequencePair {
            data1: input.keys1,
            data2: input.keys2,
        },
        input.iterable,
        get_shift,
    )
}

fn is_separated_with_whitespace(text: &[u8], word1: &InlineChunk, word2: &InlineChunk) -> bool {
    if word1.is_newline || word2.is_newline {
        return true;
    }
    text.get(word1.end..word2.start)
        .is_some_and(|slice| slice.iter().copied().any(is_space_enter_or_tab))
}

fn is_separated_at(text: &[u8], words: &[InlineChunk], index1: i64, index2: i64) -> bool {
    let word1 = usize::try_from(index1)
        .ok()
        .and_then(|index| words.get(index));
    let word2 = usize::try_from(index2)
        .ok()
        .and_then(|index| words.get(index));
    match (word1, word2) {
        (Some(word1), Some(word2)) => is_separated_with_whitespace(text, word1, word2),
        _ => false,
    }
}

fn find_sequence_edge_shift(
    text: &[u8],
    words: &[InlineChunk],
    offset: i64,
    count: usize,
    left_to_right: bool,
) -> i64 {
    for index in 0..count as i64 {
        let separated = if left_to_right {
            is_separated_at(text, words, offset + index, offset + index + 1)
        } else {
            is_separated_at(text, words, offset - index - 1, offset - index)
        };
        if separated {
            return index + 1;
        }
    }
    -1
}

pub(crate) struct WordChunkOptimizationInput<'a> {
    pub(crate) text1: &'a [u8],
    pub(crate) text2: &'a [u8],
    pub(crate) words1: &'a [InlineChunk],
    pub(crate) words2: &'a [InlineChunk],
    pub(crate) ids1: &'a [u32],
    pub(crate) ids2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) fn optimize_word_chunks(input: &WordChunkOptimizationInput<'_>) -> FairDiff {
    let get_shift = |request: ShiftRequest<'_>| -> i64 {
        let touch_words = if request.touch_left {
            input.words1
        } else {
            input.words2
        };
        let touch_text = if request.touch_left {
            input.text1
        } else {
            input.text2
        };
        let touch_start = (if request.touch_left {
            request.second.start1
        } else {
            request.second.start2
        }) as i64;
        if is_separated_at(touch_text, touch_words, touch_start - 1, touch_start) {
            return 0;
        }
        let left_shift = find_sequence_edge_shift(
            touch_text,
            touch_words,
            touch_start,
            request.expansion.forward,
            true,
        );
        if left_shift > 0 {
            return left_shift;
        }
        let right_shift = find_sequence_edge_shift(
            touch_text,
            touch_words,
            touch_start - 1,
            request.expansion.backward,
            false,
        );
        if right_shift > 0 {
            return -right_shift;
        }
        0
    };
    optimize_chunks(
        &SequencePair {
            data1: input.ids1,
            data2: input.ids2,
        },
        input.iterable,
        get_shift,
    )
}
