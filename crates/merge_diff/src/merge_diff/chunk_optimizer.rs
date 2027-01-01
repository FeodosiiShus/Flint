use crate::by_word::InlineChunk;
use crate::diff::FairDiff;
use crate::range::DiffRange;
use crate::text::is_space_enter_or_tab;

pub(crate) const UNIMPORTANT_LINE_CHAR_COUNT: usize = 3;

struct ExpandWindow<'a> {
    data1: &'a [u32],
    data2: &'a [u32],
    start1: usize,
    start2: usize,
    end1: usize,
    end2: usize,
}

fn expand_forward(window: ExpandWindow<'_>) -> usize {
    let mut start1 = window.start1;
    let mut start2 = window.start2;
    while start1 < window.end1 && start2 < window.end2 {
        let Some(left) = window.data1.get(start1) else {
            break;
        };
        let Some(right) = window.data2.get(start2) else {
            break;
        };
        if left != right {
            break;
        }
        start1 += 1;
        start2 += 1;
    }
    start1 - window.start1
}

fn expand_backward(window: ExpandWindow<'_>) -> usize {
    let mut end1 = window.end1;
    let mut end2 = window.end2;
    while window.start1 < end1 && window.start2 < end2 {
        let Some(left_index) = end1.checked_sub(1) else {
            break;
        };
        let Some(right_index) = end2.checked_sub(1) else {
            break;
        };
        let Some(left) = window.data1.get(left_index) else {
            break;
        };
        let Some(right) = window.data2.get(right_index) else {
            break;
        };
        if left != right {
            break;
        }
        end1 -= 1;
        end2 -= 1;
    }
    window.end1 - end1
}

fn shifted(value: usize, shift: i64) -> usize {
    (value as i64 + shift) as usize
}

struct RangeOptimizer<'a> {
    data1: &'a [u32],
    data2: &'a [u32],
}

fn last_two_ranges(ranges: &[DiffRange]) -> Option<(DiffRange, DiffRange)> {
    let range2 = *ranges.get(ranges.len().checked_sub(1)?)?;
    let range1 = *ranges.get(ranges.len().checked_sub(2)?)?;
    Some((range1, range2))
}

fn apply_full_overlap(ranges: &mut Vec<DiffRange>, merged: DiffRange) -> bool {
    if ranges.len() < 2 {
        return false;
    }
    ranges.pop();
    ranges.pop();
    ranges.push(merged);
    true
}

struct ShiftedRanges {
    range1: DiffRange,
    range2: DiffRange,
    shift: i64,
}

fn apply_shift(ranges: &mut Vec<DiffRange>, shifted_ranges: ShiftedRanges) {
    let ShiftedRanges {
        range1,
        range2,
        shift,
    } = shifted_ranges;
    if shift == 0 || ranges.len() < 2 {
        return;
    }
    ranges.pop();
    ranges.pop();
    ranges.push(DiffRange::new(
        range1.start1,
        shifted(range1.end1, shift),
        range1.start2,
        shifted(range1.end2, shift),
    ));
    ranges.push(DiffRange::new(
        shifted(range2.start1, shift),
        range2.end1,
        shifted(range2.start2, shift),
        range2.end2,
    ));
}

fn try_merge_last(
    optimizer: &RangeOptimizer<'_>,
    ranges: &mut Vec<DiffRange>,
    get_shift: &impl Fn(ShiftRequest<'_>) -> i64,
) -> bool {
    let Some((range1, range2)) = last_two_ranges(ranges) else {
        return false;
    };
    if range1.end1 != range2.start1 && range1.end2 != range2.start2 {
        return false;
    }
    let count1 = range1.end1 - range1.start1;
    let count2 = range2.end1 - range2.start1;
    let equal_forward = expand_forward(ExpandWindow {
        data1: optimizer.data1,
        data2: optimizer.data2,
        start1: range1.end1,
        start2: range1.end2,
        end1: range1.end1 + count2,
        end2: range1.end2 + count2,
    });
    let equal_backward = expand_backward(ExpandWindow {
        data1: optimizer.data1,
        data2: optimizer.data2,
        start1: range2.start1.saturating_sub(count1),
        start2: range2.start2.saturating_sub(count1),
        end1: range2.start1,
        end2: range2.start2,
    });
    if equal_forward == 0 && equal_backward == 0 {
        return false;
    }
    if equal_forward == count2 {
        return apply_full_overlap(
            ranges,
            DiffRange::new(
                range1.start1,
                range1.end1 + count2,
                range1.start2,
                range1.end2 + count2,
            ),
        );
    }
    if equal_backward == count1 {
        return apply_full_overlap(
            ranges,
            DiffRange::new(
                range2.start1.saturating_sub(count1),
                range2.end1,
                range2.start2.saturating_sub(count1),
                range2.end2,
            ),
        );
    }
    let shift = get_shift(ShiftRequest {
        touch_left: range1.end1 == range2.start1,
        equal_forward,
        equal_backward,
        range1: &range1,
        range2: &range2,
    });
    apply_shift(
        ranges,
        ShiftedRanges {
            range1,
            range2,
            shift,
        },
    );
    false
}

fn process_last_ranges(
    optimizer: &RangeOptimizer<'_>,
    ranges: &mut Vec<DiffRange>,
    get_shift: &impl Fn(ShiftRequest<'_>) -> i64,
) {
    while try_merge_last(optimizer, ranges, get_shift) {}
}

pub(crate) struct OptimizeChunksInput<'a> {
    pub(crate) data1: &'a [u32],
    pub(crate) data2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) struct ShiftRequest<'a> {
    pub(crate) touch_left: bool,
    pub(crate) equal_forward: usize,
    pub(crate) equal_backward: usize,
    pub(crate) range1: &'a DiffRange,
    pub(crate) range2: &'a DiffRange,
}

pub(crate) fn optimize_chunks(
    input: OptimizeChunksInput<'_>,
    get_shift: impl Fn(ShiftRequest<'_>) -> i64,
) -> FairDiff {
    let OptimizeChunksInput {
        data1,
        data2,
        iterable,
    } = input;
    let mut ranges: Vec<DiffRange> = Vec::new();
    for range in iterable.unchanged() {
        ranges.push(range);
        process_last_ranges(&RangeOptimizer { data1, data2 }, &mut ranges, &get_shift);
    }
    FairDiff::from_unchanged(&ranges, data1.len(), data2.len())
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

pub(crate) struct LineChunkOptimizeInput<'a> {
    pub(crate) keys1: &'a [u32],
    pub(crate) keys2: &'a [u32],
    pub(crate) non_space1: &'a [usize],
    pub(crate) non_space2: &'a [usize],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) fn optimize_line_chunks(input: LineChunkOptimizeInput<'_>) -> FairDiff {
    let LineChunkOptimizeInput {
        keys1,
        keys2,
        non_space1,
        non_space2,
        iterable,
    } = input;
    let unchanged_boundary_shift = |touch_left: bool,
                                    equal_forward: usize,
                                    equal_backward: usize,
                                    range2: &DiffRange,
                                    threshold: usize| {
        let touch_lines = if touch_left { non_space1 } else { non_space2 };
        let touch_start = if touch_left {
            range2.start1
        } else {
            range2.start2
        };
        let shift_forward =
            find_next_unimportant_line(touch_lines, touch_start, equal_forward + 1, threshold);
        let shift_backward = find_prev_unimportant_line(
            touch_lines,
            touch_start as i64 - 1,
            equal_backward + 1,
            threshold,
        );
        shift_from_boundaries(shift_forward, shift_backward)
    };
    let changed_boundary_shift = |touch_left: bool,
                                  equal_forward: usize,
                                  equal_backward: usize,
                                  range1: &DiffRange,
                                  range2: &DiffRange,
                                  threshold: usize| {
        let non_touch_lines = if touch_left { non_space2 } else { non_space1 };
        let change_start = if touch_left { range1.end2 } else { range1.end1 };
        let change_end = if touch_left {
            range2.start2
        } else {
            range2.start1
        };
        let shift_forward =
            find_next_unimportant_line(non_touch_lines, change_start, equal_forward + 1, threshold);
        let shift_backward = find_prev_unimportant_line(
            non_touch_lines,
            change_end as i64 - 1,
            equal_backward + 1,
            threshold,
        );
        shift_from_boundaries(shift_forward, shift_backward)
    };
    let get_shift = |request: ShiftRequest<'_>| {
        let attempts = [
            unchanged_boundary_shift(
                request.touch_left,
                request.equal_forward,
                request.equal_backward,
                request.range2,
                0,
            ),
            changed_boundary_shift(
                request.touch_left,
                request.equal_forward,
                request.equal_backward,
                request.range1,
                request.range2,
                0,
            ),
            unchanged_boundary_shift(
                request.touch_left,
                request.equal_forward,
                request.equal_backward,
                request.range2,
                UNIMPORTANT_LINE_CHAR_COUNT,
            ),
            changed_boundary_shift(
                request.touch_left,
                request.equal_forward,
                request.equal_backward,
                request.range1,
                request.range2,
                UNIMPORTANT_LINE_CHAR_COUNT,
            ),
        ];
        attempts.into_iter().flatten().next().unwrap_or(0)
    };
    optimize_chunks(
        OptimizeChunksInput {
            data1: keys1,
            data2: keys2,
            iterable,
        },
        get_shift,
    )
}

fn is_separated_with_whitespace(text: &[u8], word1: &InlineChunk, word2: &InlineChunk) -> bool {
    if word1.is_newline || word2.is_newline {
        return true;
    }
    (word1.end..word2.start).any(|index| {
        text.get(index)
            .is_some_and(|&byte| is_space_enter_or_tab(byte))
    })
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

pub(crate) struct WordChunkOptimizeInput<'a> {
    pub(crate) text1: &'a [u8],
    pub(crate) text2: &'a [u8],
    pub(crate) words1: &'a [InlineChunk],
    pub(crate) words2: &'a [InlineChunk],
    pub(crate) ids1: &'a [u32],
    pub(crate) ids2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) fn optimize_word_chunks(input: WordChunkOptimizeInput<'_>) -> FairDiff {
    let WordChunkOptimizeInput {
        text1,
        text2,
        words1,
        words2,
        ids1,
        ids2,
        iterable,
    } = input;
    let get_shift = |request: ShiftRequest<'_>| {
        let touch_words = if request.touch_left { words1 } else { words2 };
        let touch_text = if request.touch_left { text1 } else { text2 };
        let touch_start = (if request.touch_left {
            request.range2.start1
        } else {
            request.range2.start2
        }) as i64;
        if is_separated_at(touch_text, touch_words, touch_start - 1, touch_start) {
            return 0;
        }
        let left_shift = find_sequence_edge_shift(
            touch_text,
            touch_words,
            touch_start,
            request.equal_forward,
            true,
        );
        if left_shift > 0 {
            return left_shift;
        }
        let right_shift = find_sequence_edge_shift(
            touch_text,
            touch_words,
            touch_start - 1,
            request.equal_backward,
            false,
        );
        if right_shift > 0 {
            return -right_shift;
        }
        0
    };
    optimize_chunks(
        OptimizeChunksInput {
            data1: ids1,
            data2: ids2,
            iterable,
        },
        get_shift,
    )
}
