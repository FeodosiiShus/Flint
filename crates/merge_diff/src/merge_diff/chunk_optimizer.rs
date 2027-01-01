use crate::by_word::InlineChunk;
use crate::diff::FairDiff;
use crate::range::DiffRange;
use crate::text::is_space_enter_or_tab;

pub(crate) const UNIMPORTANT_LINE_CHAR_COUNT: usize = 3;

struct ExpandInput<'a> {
    data1: &'a [u32],
    data2: &'a [u32],
    start1: usize,
    start2: usize,
    end1: usize,
    end2: usize,
}

fn expand_forward(input: ExpandInput<'_>) -> usize {
    let slice1 = input.data1.get(input.start1..input.end1).unwrap_or(&[]);
    let slice2 = input.data2.get(input.start2..input.end2).unwrap_or(&[]);
    slice1
        .iter()
        .zip(slice2.iter())
        .take_while(|(a, b)| a == b)
        .count()
}

fn expand_backward(input: ExpandInput<'_>) -> usize {
    let slice1 = input.data1.get(input.start1..input.end1).unwrap_or(&[]);
    let slice2 = input.data2.get(input.start2..input.end2).unwrap_or(&[]);
    slice1
        .iter()
        .rev()
        .zip(slice2.iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
}

fn shifted(value: usize, shift: i64) -> usize {
    (value as i64 + shift) as usize
}

struct ProcessInput<'a> {
    data1: &'a [u32],
    data2: &'a [u32],
    ranges: &'a mut Vec<DiffRange>,
}

struct LastRanges {
    range1: DiffRange,
    range2: DiffRange,
    count1: usize,
    count2: usize,
    equal_forward: usize,
    equal_backward: usize,
}

fn last_ranges(input: &ProcessInput<'_>) -> Option<LastRanges> {
    let (&range2, rest) = input.ranges.split_last()?;
    let &range1 = rest.last()?;
    if range1.end1 != range2.start1 && range1.end2 != range2.start2 {
        return None;
    }
    let count1 = range1.end1.saturating_sub(range1.start1);
    let count2 = range2.end1.saturating_sub(range2.start1);
    let equal_forward = expand_forward(ExpandInput {
        data1: input.data1,
        data2: input.data2,
        start1: range1.end1,
        start2: range1.end2,
        end1: range1.end1 + count2,
        end2: range1.end2 + count2,
    });
    let equal_backward = expand_backward(ExpandInput {
        data1: input.data1,
        data2: input.data2,
        start1: range2.start1.saturating_sub(count1),
        start2: range2.start2.saturating_sub(count1),
        end1: range2.start1,
        end2: range2.start2,
    });
    if equal_forward == 0 && equal_backward == 0 {
        return None;
    }
    Some(LastRanges {
        range1,
        range2,
        count1,
        count2,
        equal_forward,
        equal_backward,
    })
}

fn pop_last_two(ranges: &mut Vec<DiffRange>) {
    ranges.pop();
    ranges.pop();
}

pub(crate) struct ShiftInput<'a> {
    pub(crate) touch_left: bool,
    pub(crate) equal_forward: usize,
    pub(crate) equal_backward: usize,
    pub(crate) range1: &'a DiffRange,
    pub(crate) range2: &'a DiffRange,
}

fn process_last_ranges(input: ProcessInput<'_>, get_shift: &dyn Fn(ShiftInput<'_>) -> i64) {
    loop {
        let Some(last) = last_ranges(&input) else {
            return;
        };
        let LastRanges {
            range1,
            range2,
            count1,
            count2,
            equal_forward,
            equal_backward,
        } = last;
        if equal_forward == count2 {
            pop_last_two(input.ranges);
            input.ranges.push(DiffRange::new(
                range1.start1,
                range1.end1 + count2,
                range1.start2,
                range1.end2 + count2,
            ));
            continue;
        }
        if equal_backward == count1 {
            pop_last_two(input.ranges);
            input.ranges.push(DiffRange::new(
                range2.start1.saturating_sub(count1),
                range2.end1,
                range2.start2.saturating_sub(count1),
                range2.end2,
            ));
            continue;
        }
        let shift = get_shift(ShiftInput {
            touch_left: range1.end1 == range2.start1,
            equal_forward,
            equal_backward,
            range1: &range1,
            range2: &range2,
        });
        if shift != 0 {
            pop_last_two(input.ranges);
            input.ranges.push(DiffRange::new(
                range1.start1,
                shifted(range1.end1, shift),
                range1.start2,
                shifted(range1.end2, shift),
            ));
            input.ranges.push(DiffRange::new(
                shifted(range2.start1, shift),
                range2.end1,
                shifted(range2.start2, shift),
                range2.end2,
            ));
        }
        return;
    }
}

pub(crate) struct OptimizeInput<'a> {
    pub(crate) data1: &'a [u32],
    pub(crate) data2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) fn optimize_chunks(
    input: OptimizeInput<'_>,
    get_shift: &dyn Fn(ShiftInput<'_>) -> i64,
) -> FairDiff {
    let mut ranges: Vec<DiffRange> = Vec::new();
    for range in input.iterable.unchanged() {
        ranges.push(range);
        process_last_ranges(
            ProcessInput {
                data1: input.data1,
                data2: input.data2,
                ranges: &mut ranges,
            },
            get_shift,
        );
    }
    FairDiff::from_unchanged(&ranges, input.data1.len(), input.data2.len())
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

pub(crate) struct OptimizeLineInput<'a> {
    pub(crate) keys1: &'a [u32],
    pub(crate) keys2: &'a [u32],
    pub(crate) non_space1: &'a [usize],
    pub(crate) non_space2: &'a [usize],
    pub(crate) iterable: &'a FairDiff,
}

struct BoundaryShiftInput<'a> {
    touch_left: bool,
    equal_forward: usize,
    equal_backward: usize,
    range1: &'a DiffRange,
    range2: &'a DiffRange,
    threshold: usize,
    non_space1: &'a [usize],
    non_space2: &'a [usize],
}

fn unchanged_boundary_shift(input: BoundaryShiftInput<'_>) -> Option<i64> {
    let touch_lines = if input.touch_left {
        input.non_space1
    } else {
        input.non_space2
    };
    let touch_start = if input.touch_left {
        input.range2.start1
    } else {
        input.range2.start2
    };
    let shift_forward = find_next_unimportant_line(
        touch_lines,
        touch_start,
        input.equal_forward + 1,
        input.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        touch_lines,
        touch_start as i64 - 1,
        input.equal_backward + 1,
        input.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

fn changed_boundary_shift(input: BoundaryShiftInput<'_>) -> Option<i64> {
    let non_touch_lines = if input.touch_left {
        input.non_space2
    } else {
        input.non_space1
    };
    let change_start = if input.touch_left {
        input.range1.end2
    } else {
        input.range1.end1
    };
    let change_end = if input.touch_left {
        input.range2.start2
    } else {
        input.range2.start1
    };
    let shift_forward = find_next_unimportant_line(
        non_touch_lines,
        change_start,
        input.equal_forward + 1,
        input.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        non_touch_lines,
        change_end as i64 - 1,
        input.equal_backward + 1,
        input.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

struct LineShiftInput<'a> {
    shift: ShiftInput<'a>,
    non_space1: &'a [usize],
    non_space2: &'a [usize],
}

fn line_shift(input: LineShiftInput<'_>) -> i64 {
    let base = BoundaryShiftInput {
        touch_left: input.shift.touch_left,
        equal_forward: input.shift.equal_forward,
        equal_backward: input.shift.equal_backward,
        range1: input.shift.range1,
        range2: input.shift.range2,
        threshold: 0,
        non_space1: input.non_space1,
        non_space2: input.non_space2,
    };
    if let Some(value) = unchanged_boundary_shift(BoundaryShiftInput { ..base }) {
        return value;
    }
    if let Some(value) = changed_boundary_shift(BoundaryShiftInput { ..base }) {
        return value;
    }
    let strict = BoundaryShiftInput {
        threshold: UNIMPORTANT_LINE_CHAR_COUNT,
        ..base
    };
    if let Some(value) = unchanged_boundary_shift(BoundaryShiftInput { ..strict }) {
        return value;
    }
    changed_boundary_shift(strict).unwrap_or(0)
}

pub(crate) fn optimize_line_chunks(input: OptimizeLineInput<'_>) -> FairDiff {
    let OptimizeLineInput {
        keys1,
        keys2,
        non_space1,
        non_space2,
        iterable,
    } = input;
    let get_shift = |shift: ShiftInput<'_>| {
        line_shift(LineShiftInput {
            shift,
            non_space1,
            non_space2,
        })
    };
    optimize_chunks(
        OptimizeInput {
            data1: keys1,
            data2: keys2,
            iterable,
        },
        &get_shift,
    )
}

fn is_separated_with_whitespace(text: &[u8], word1: &InlineChunk, word2: &InlineChunk) -> bool {
    if word1.is_newline || word2.is_newline {
        return true;
    }
    text.get(word1.end..word2.start)
        .unwrap_or(&[])
        .iter()
        .copied()
        .any(is_space_enter_or_tab)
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

pub(crate) struct OptimizeWordInput<'a> {
    pub(crate) text1: &'a [u8],
    pub(crate) text2: &'a [u8],
    pub(crate) words1: &'a [InlineChunk],
    pub(crate) words2: &'a [InlineChunk],
    pub(crate) ids1: &'a [u32],
    pub(crate) ids2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

struct WordShiftInput<'a> {
    shift: ShiftInput<'a>,
    text1: &'a [u8],
    text2: &'a [u8],
    words1: &'a [InlineChunk],
    words2: &'a [InlineChunk],
}

fn word_shift(input: WordShiftInput<'_>) -> i64 {
    let touch_left = input.shift.touch_left;
    let touch_words = if touch_left {
        input.words1
    } else {
        input.words2
    };
    let touch_text = if touch_left { input.text1 } else { input.text2 };
    let touch_start = (if touch_left {
        input.shift.range2.start1
    } else {
        input.shift.range2.start2
    }) as i64;
    if is_separated_at(touch_text, touch_words, touch_start - 1, touch_start) {
        return 0;
    }
    let left_shift = find_sequence_edge_shift(
        touch_text,
        touch_words,
        touch_start,
        input.shift.equal_forward,
        true,
    );
    if left_shift > 0 {
        return left_shift;
    }
    let right_shift = find_sequence_edge_shift(
        touch_text,
        touch_words,
        touch_start - 1,
        input.shift.equal_backward,
        false,
    );
    if right_shift > 0 {
        return -right_shift;
    }
    0
}

pub(crate) fn optimize_word_chunks(input: OptimizeWordInput<'_>) -> FairDiff {
    let OptimizeWordInput {
        text1,
        text2,
        words1,
        words2,
        ids1,
        ids2,
        iterable,
    } = input;
    let get_shift = |shift: ShiftInput<'_>| {
        word_shift(WordShiftInput {
            shift,
            text1,
            text2,
            words1,
            words2,
        })
    };
    optimize_chunks(
        OptimizeInput {
            data1: ids1,
            data2: ids2,
            iterable,
        },
        &get_shift,
    )
}
