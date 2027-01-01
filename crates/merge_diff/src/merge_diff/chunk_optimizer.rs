use crate::by_word::InlineChunk;
use crate::diff::FairDiff;
use crate::range::DiffRange;
use crate::text::is_space_enter_or_tab;

pub(crate) const UNIMPORTANT_LINE_CHAR_COUNT: usize = 3;

#[derive(Clone, Copy)]
pub(crate) struct TwoData<'a> {
    pub(crate) first: &'a [u32],
    pub(crate) second: &'a [u32],
}

pub(crate) struct ShiftInput<'a> {
    pub(crate) touch_left: bool,
    pub(crate) equal_forward: usize,
    pub(crate) equal_backward: usize,
    pub(crate) range1: &'a DiffRange,
    pub(crate) range2: &'a DiffRange,
}

fn expand_forward(data: TwoData, range: DiffRange) -> usize {
    let first = data.first.get(range.start1..range.end1).unwrap_or(&[]);
    let second = data.second.get(range.start2..range.end2).unwrap_or(&[]);
    first
        .iter()
        .zip(second)
        .take_while(|(first_value, second_value)| first_value == second_value)
        .count()
}

fn expand_backward(data: TwoData, range: DiffRange) -> usize {
    let first = data.first.get(range.start1..range.end1).unwrap_or(&[]);
    let second = data.second.get(range.start2..range.end2).unwrap_or(&[]);
    first
        .iter()
        .rev()
        .zip(second.iter().rev())
        .take_while(|(first_value, second_value)| first_value == second_value)
        .count()
}

pub(crate) struct ChunkOptimization<'a> {
    pub(crate) data: TwoData<'a>,
    pub(crate) iterable: &'a FairDiff,
}

impl ChunkOptimization<'_> {
    pub(crate) fn optimize(&self, get_shift: impl Fn(ShiftInput) -> i64) -> FairDiff {
        let mut ranges: Vec<DiffRange> = Vec::new();
        for range in self.iterable.unchanged() {
            ranges.push(range);
            LastRanges {
                data: self.data,
                ranges: &mut ranges,
                get_shift: &get_shift,
                range1: DiffRange::new(0, 0, 0, 0),
                range2: DiffRange::new(0, 0, 0, 0),
                equal_forward: 0,
                equal_backward: 0,
            }
            .process();
        }
        FairDiff::from_unchanged(&ranges, self.data.first.len(), self.data.second.len())
    }
}

struct LastRanges<'a> {
    data: TwoData<'a>,
    ranges: &'a mut Vec<DiffRange>,
    get_shift: &'a dyn Fn(ShiftInput) -> i64,
    range1: DiffRange,
    range2: DiffRange,
    equal_forward: usize,
    equal_backward: usize,
}

impl LastRanges<'_> {
    fn process(&mut self) {
        loop {
            let Some((range1, range2)) = last_two_ranges(self.ranges) else {
                return;
            };
            self.range1 = range1;
            self.range2 = range2;
            if !self.ranges_touch() {
                return;
            }
            let count1 = range1.end1 - range1.start1;
            let count2 = range2.end1 - range2.start1;
            self.equal_forward = expand_forward(
                self.data,
                DiffRange::new(
                    range1.end1,
                    range1.end1 + count2,
                    range1.end2,
                    range1.end2 + count2,
                ),
            );
            self.equal_backward = expand_backward(
                self.data,
                DiffRange::new(
                    range2.start1.saturating_sub(count1),
                    range2.start1,
                    range2.start2.saturating_sub(count1),
                    range2.start2,
                ),
            );
            if self.equal_forward == 0 && self.equal_backward == 0 {
                return;
            }
            if self.merge_forward(count2) || self.merge_backward(count1) {
                continue;
            }
            self.apply_shift();
            return;
        }
    }

    fn ranges_touch(&self) -> bool {
        self.range1.end1 == self.range2.start1 || self.range1.end2 == self.range2.start2
    }

    fn merge_forward(&mut self, count2: usize) -> bool {
        if self.equal_forward != count2 {
            return false;
        }
        self.ranges.pop();
        self.ranges.pop();
        self.ranges.push(DiffRange::new(
            self.range1.start1,
            self.range1.end1 + count2,
            self.range1.start2,
            self.range1.end2 + count2,
        ));
        true
    }

    fn merge_backward(&mut self, count1: usize) -> bool {
        if self.equal_backward != count1 {
            return false;
        }
        self.ranges.pop();
        self.ranges.pop();
        self.ranges.push(DiffRange::new(
            self.range2.start1.saturating_sub(count1),
            self.range2.end1,
            self.range2.start2.saturating_sub(count1),
            self.range2.end2,
        ));
        true
    }

    fn apply_shift(&mut self) {
        let touch_left = self.range1.end1 == self.range2.start1;
        let shift = (self.get_shift)(ShiftInput {
            touch_left,
            equal_forward: self.equal_forward,
            equal_backward: self.equal_backward,
            range1: &self.range1,
            range2: &self.range2,
        });
        if shift != 0 {
            self.ranges.pop();
            self.ranges.pop();
            self.ranges.push(DiffRange::new(
                self.range1.start1,
                shifted(self.range1.end1, shift),
                self.range1.start2,
                shifted(self.range1.end2, shift),
            ));
            self.ranges.push(DiffRange::new(
                shifted(self.range2.start1, shift),
                self.range2.end1,
                shifted(self.range2.start2, shift),
                self.range2.end2,
            ));
        }
    }
}

fn last_two_ranges(ranges: &[DiffRange]) -> Option<(DiffRange, DiffRange)> {
    let mut reversed = ranges.iter().rev();
    let range2 = reversed.next().copied()?;
    let range1 = reversed.next().copied()?;
    Some((range1, range2))
}

fn shifted(value: usize, shift: i64) -> usize {
    (value as i64 + shift) as usize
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

pub(crate) struct LineChunkOptimization<'a> {
    pub(crate) keys1: &'a [u32],
    pub(crate) keys2: &'a [u32],
    pub(crate) non_space1: &'a [usize],
    pub(crate) non_space2: &'a [usize],
    pub(crate) iterable: &'a FairDiff,
}

#[derive(Clone, Copy)]
struct UnchangedBoundary<'a> {
    touch_left: bool,
    equal_forward: usize,
    equal_backward: usize,
    range2: &'a DiffRange,
}

#[derive(Clone, Copy)]
struct ChangedBoundary<'a> {
    touch_left: bool,
    equal_forward: usize,
    equal_backward: usize,
    range1: &'a DiffRange,
    range2: &'a DiffRange,
}

impl LineChunkOptimization<'_> {
    pub(crate) fn optimize(&self) -> FairDiff {
        let get_shift = |input: ShiftInput| {
            let boundary = UnchangedBoundary {
                touch_left: input.touch_left,
                equal_forward: input.equal_forward,
                equal_backward: input.equal_backward,
                range2: input.range2,
            };
            let changed = ChangedBoundary {
                touch_left: input.touch_left,
                equal_forward: input.equal_forward,
                equal_backward: input.equal_backward,
                range1: input.range1,
                range2: input.range2,
            };
            let attempts = [
                self.unchanged_boundary_shift(boundary, 0),
                self.changed_boundary_shift(changed, 0),
                self.unchanged_boundary_shift(boundary, UNIMPORTANT_LINE_CHAR_COUNT),
                self.changed_boundary_shift(changed, UNIMPORTANT_LINE_CHAR_COUNT),
            ];
            attempts.into_iter().flatten().next().unwrap_or(0)
        };
        ChunkOptimization {
            data: TwoData {
                first: self.keys1,
                second: self.keys2,
            },
            iterable: self.iterable,
        }
        .optimize(get_shift)
    }

    fn unchanged_boundary_shift(
        &self,
        boundary: UnchangedBoundary,
        threshold: usize,
    ) -> Option<i64> {
        let touch_lines = if boundary.touch_left {
            self.non_space1
        } else {
            self.non_space2
        };
        let touch_start = if boundary.touch_left {
            boundary.range2.start1
        } else {
            boundary.range2.start2
        };
        let shift_forward = find_next_unimportant_line(
            touch_lines,
            touch_start,
            boundary.equal_forward + 1,
            threshold,
        );
        let shift_backward = find_prev_unimportant_line(
            touch_lines,
            touch_start as i64 - 1,
            boundary.equal_backward + 1,
            threshold,
        );
        shift_from_boundaries(shift_forward, shift_backward)
    }

    fn changed_boundary_shift(&self, boundary: ChangedBoundary, threshold: usize) -> Option<i64> {
        let non_touch_lines = if boundary.touch_left {
            self.non_space2
        } else {
            self.non_space1
        };
        let change_start = if boundary.touch_left {
            boundary.range1.end2
        } else {
            boundary.range1.end1
        };
        let change_end = if boundary.touch_left {
            boundary.range2.start2
        } else {
            boundary.range2.start1
        };
        let shift_forward = find_next_unimportant_line(
            non_touch_lines,
            change_start,
            boundary.equal_forward + 1,
            threshold,
        );
        let shift_backward = find_prev_unimportant_line(
            non_touch_lines,
            change_end as i64 - 1,
            boundary.equal_backward + 1,
            threshold,
        );
        shift_from_boundaries(shift_forward, shift_backward)
    }
}

fn is_separated_with_whitespace(text: &[u8], word1: &InlineChunk, word2: &InlineChunk) -> bool {
    if word1.is_newline || word2.is_newline {
        return true;
    }
    text.get(word1.end..word2.start)
        .is_some_and(|between| between.iter().any(|&byte| is_space_enter_or_tab(byte)))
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

pub(crate) struct WordChunkOptimization<'a> {
    pub(crate) text1: &'a [u8],
    pub(crate) text2: &'a [u8],
    pub(crate) words1: &'a [InlineChunk],
    pub(crate) words2: &'a [InlineChunk],
    pub(crate) ids1: &'a [u32],
    pub(crate) ids2: &'a [u32],
    pub(crate) iterable: &'a FairDiff,
}

impl WordChunkOptimization<'_> {
    pub(crate) fn optimize(&self) -> FairDiff {
        let text1 = self.text1;
        let text2 = self.text2;
        let words1 = self.words1;
        let words2 = self.words2;
        let ids1 = self.ids1;
        let ids2 = self.ids2;
        let iterable = self.iterable;
        let get_shift = |input: ShiftInput| {
            let touch_left = input.touch_left;
            let equal_forward = input.equal_forward;
            let equal_backward = input.equal_backward;
            let range2 = input.range2;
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
        ChunkOptimization {
            data: TwoData {
                first: ids1,
                second: ids2,
            },
            iterable,
        }
        .optimize(get_shift)
    }
}
