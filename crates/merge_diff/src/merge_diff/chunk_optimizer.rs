use crate::by_word::InlineChunk;
use crate::diff::FairDiff;
use crate::range::DiffRange;
use crate::text::is_space_enter_or_tab;

pub(crate) const UNIMPORTANT_LINE_CHAR_COUNT: usize = 3;

#[derive(Clone, Copy)]
pub(crate) struct ShiftRequest<'a> {
    pub(crate) touch_left: bool,
    pub(crate) equal_forward: usize,
    pub(crate) equal_backward: usize,
    pub(crate) range1: &'a DiffRange,
    pub(crate) range2: &'a DiffRange,
}

#[derive(Clone, Copy)]
pub(crate) struct ChunkData<'a> {
    pub(crate) first: &'a [u32],
    pub(crate) second: &'a [u32],
}

#[derive(Clone, Copy)]
struct LastRanges {
    first: DiffRange,
    second: DiffRange,
}

impl LastRanges {
    fn touches(&self) -> bool {
        self.first.end1 == self.second.start1 || self.first.end2 == self.second.start2
    }
}

enum LastResolution {
    Continue,
    Return,
}

impl ChunkData<'_> {
    fn expand_forward(&self, bounds: DiffRange) -> usize {
        let (Some(first), Some(second)) = (
            self.first.get(bounds.start1..bounds.end1),
            self.second.get(bounds.start2..bounds.end2),
        ) else {
            return 0;
        };
        first
            .iter()
            .zip(second)
            .take_while(|(value1, value2)| value1 == value2)
            .count()
    }

    fn expand_backward(&self, bounds: DiffRange) -> usize {
        let (Some(first), Some(second)) = (
            self.first.get(bounds.start1..bounds.end1),
            self.second.get(bounds.start2..bounds.end2),
        ) else {
            return 0;
        };
        first
            .iter()
            .rev()
            .zip(second.iter().rev())
            .take_while(|(value1, value2)| value1 == value2)
            .count()
    }
}

fn last_two_ranges(ranges: &[DiffRange]) -> Option<LastRanges> {
    let mut ranges = ranges.iter().rev();
    let second = ranges.next().copied()?;
    let first = ranges.next().copied()?;
    Some(LastRanges { first, second })
}

fn replace_last_two(ranges: &mut Vec<DiffRange>, replacements: &[DiffRange]) {
    ranges.pop();
    ranges.pop();
    ranges.extend_from_slice(replacements);
}

fn shifted(value: usize, shift: i64) -> usize {
    (value as i64 + shift) as usize
}

fn process_last_ranges(
    data: ChunkData<'_>,
    ranges: &mut Vec<DiffRange>,
    get_shift: &impl Fn(ShiftRequest<'_>) -> i64,
) {
    loop {
        match resolve_last_ranges(data, ranges, get_shift) {
            LastResolution::Continue => continue,
            LastResolution::Return => return,
        }
    }
}

fn resolve_last_ranges(
    data: ChunkData<'_>,
    ranges: &mut Vec<DiffRange>,
    get_shift: &impl Fn(ShiftRequest<'_>) -> i64,
) -> LastResolution {
    let Some(last) = last_two_ranges(ranges) else {
        return LastResolution::Return;
    };
    if !last.touches() {
        return LastResolution::Return;
    }
    let (range1, range2) = (last.first, last.second);
    let count1 = range1.end1 - range1.start1;
    let count2 = range2.end1 - range2.start1;
    let equal_forward = data.expand_forward(DiffRange::new(
        range1.end1,
        range1.end1 + count2,
        range1.end2,
        range1.end2 + count2,
    ));
    let equal_backward = data.expand_backward(DiffRange::new(
        range2.start1 - count1,
        range2.start1,
        range2.start2 - count1,
        range2.start2,
    ));
    if equal_forward == 0 && equal_backward == 0 {
        return LastResolution::Return;
    }
    if equal_forward == count2 {
        replace_last_two(
            ranges,
            &[DiffRange::new(
                range1.start1,
                range1.end1 + count2,
                range1.start2,
                range1.end2 + count2,
            )],
        );
        return LastResolution::Continue;
    }
    if equal_backward == count1 {
        replace_last_two(
            ranges,
            &[DiffRange::new(
                range2.start1 - count1,
                range2.end1,
                range2.start2 - count1,
                range2.end2,
            )],
        );
        return LastResolution::Continue;
    }
    let shift = get_shift(ShiftRequest {
        touch_left: range1.end1 == range2.start1,
        equal_forward,
        equal_backward,
        range1: &range1,
        range2: &range2,
    });
    if shift != 0 {
        replace_last_two(
            ranges,
            &[
                DiffRange::new(
                    range1.start1,
                    shifted(range1.end1, shift),
                    range1.start2,
                    shifted(range1.end2, shift),
                ),
                DiffRange::new(
                    shifted(range2.start1, shift),
                    range2.end1,
                    shifted(range2.start2, shift),
                    range2.end2,
                ),
            ],
        );
    }
    LastResolution::Return
}

pub(crate) fn optimize_chunks(
    data: ChunkData<'_>,
    iterable: &FairDiff,
    get_shift: impl Fn(ShiftRequest<'_>) -> i64,
) -> FairDiff {
    let mut ranges: Vec<DiffRange> = Vec::new();
    for range in iterable.unchanged() {
        ranges.push(range);
        process_last_ranges(data, &mut ranges, &get_shift);
    }
    FairDiff::from_unchanged(&ranges, data.first.len(), data.second.len())
}

pub(crate) struct LineChunkInput<'a> {
    pub(crate) keys1: &'a [u32],
    pub(crate) keys2: &'a [u32],
    pub(crate) non_space1: &'a [usize],
    pub(crate) non_space2: &'a [usize],
    pub(crate) iterable: &'a FairDiff,
}

pub(crate) struct WordChunkInput<'a> {
    pub(crate) text1: &'a [u8],
    pub(crate) text2: &'a [u8],
    pub(crate) words1: &'a [InlineChunk],
    pub(crate) words2: &'a [InlineChunk],
    pub(crate) ids1: &'a [u32],
    pub(crate) ids2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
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

#[derive(Clone, Copy)]
struct LineBoundaries<'a> {
    first: &'a [usize],
    second: &'a [usize],
}

struct UnchangedBoundary<'a> {
    request: ShiftRequest<'a>,
    threshold: usize,
}

struct ChangedBoundary<'a> {
    request: ShiftRequest<'a>,
    threshold: usize,
}

fn unchanged_boundary_shift(
    lines: LineBoundaries<'_>,
    boundary: UnchangedBoundary<'_>,
) -> Option<i64> {
    let request = boundary.request;
    let touch_lines = if request.touch_left {
        lines.first
    } else {
        lines.second
    };
    let touch_start = if request.touch_left {
        request.range2.start1
    } else {
        request.range2.start2
    };
    let shift_forward = find_next_unimportant_line(
        touch_lines,
        touch_start,
        request.equal_forward + 1,
        boundary.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        touch_lines,
        touch_start as i64 - 1,
        request.equal_backward + 1,
        boundary.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

fn changed_boundary_shift(lines: LineBoundaries<'_>, boundary: ChangedBoundary<'_>) -> Option<i64> {
    let request = boundary.request;
    let non_touch_lines = if request.touch_left {
        lines.second
    } else {
        lines.first
    };
    let change_start = if request.touch_left {
        request.range1.end2
    } else {
        request.range1.end1
    };
    let change_end = if request.touch_left {
        request.range2.start2
    } else {
        request.range2.start1
    };
    let shift_forward = find_next_unimportant_line(
        non_touch_lines,
        change_start,
        request.equal_forward + 1,
        boundary.threshold,
    );
    let shift_backward = find_prev_unimportant_line(
        non_touch_lines,
        change_end as i64 - 1,
        request.equal_backward + 1,
        boundary.threshold,
    );
    shift_from_boundaries(shift_forward, shift_backward)
}

pub(crate) fn optimize_line_chunks(input: LineChunkInput<'_>) -> FairDiff {
    let LineChunkInput {
        keys1,
        keys2,
        non_space1,
        non_space2,
        iterable,
    } = input;
    let lines = LineBoundaries {
        first: non_space1,
        second: non_space2,
    };
    let get_shift = |request: ShiftRequest<'_>| {
        let attempts = [
            unchanged_boundary_shift(
                lines,
                UnchangedBoundary {
                    request,
                    threshold: 0,
                },
            ),
            changed_boundary_shift(
                lines,
                ChangedBoundary {
                    request,
                    threshold: 0,
                },
            ),
            unchanged_boundary_shift(
                lines,
                UnchangedBoundary {
                    request,
                    threshold: UNIMPORTANT_LINE_CHAR_COUNT,
                },
            ),
            changed_boundary_shift(
                lines,
                ChangedBoundary {
                    request,
                    threshold: UNIMPORTANT_LINE_CHAR_COUNT,
                },
            ),
        ];
        attempts.into_iter().flatten().next().unwrap_or(0)
    };
    optimize_chunks(
        ChunkData {
            first: keys1,
            second: keys2,
        },
        iterable,
        get_shift,
    )
}

fn is_separated_with_whitespace(text: &[u8], word1: &InlineChunk, word2: &InlineChunk) -> bool {
    if word1.is_newline || word2.is_newline {
        return true;
    }
    text.get(word1.end..word2.start)
        .is_some_and(|between| between.iter().any(|byte| is_space_enter_or_tab(*byte)))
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

pub(crate) fn optimize_word_chunks(input: WordChunkInput<'_>) -> FairDiff {
    let WordChunkInput {
        text1,
        text2,
        words1,
        words2,
        ids1,
        ids2,
        iterable,
    } = input;
    let get_shift = |request: ShiftRequest<'_>| {
        let ShiftRequest {
            touch_left,
            equal_forward,
            equal_backward,
            range2,
            ..
        } = request;
        let touch_words = if touch_left { words1 } else { words2 };
        let touch_text = if touch_left { text1 } else { text2 };
        let touch_start = (if touch_left {
            range2.start1
        } else {
            range2.start2
        }) as i64;
        if is_separated_at(touch_text, touch_words, touch_start - 1, touch_start) {
            return 0;
        }
        let left_shift =
            find_sequence_edge_shift(touch_text, touch_words, touch_start, equal_forward, true);
        if left_shift > 0 {
            return left_shift;
        }
        let right_shift = find_sequence_edge_shift(
            touch_text,
            touch_words,
            touch_start - 1,
            equal_backward,
            false,
        );
        if right_shift > 0 {
            return -right_shift;
        }
        0
    };
    optimize_chunks(
        ChunkData {
            first: ids1,
            second: ids2,
        },
        iterable,
        get_shift,
    )
}
