use std::collections::HashMap;

use crate::ComparisonError;

const MYERS_BASE_THRESHOLD: i64 = 20000;

#[derive(Clone, Debug, Default)]
pub(crate) struct Bits {
    bits: Vec<bool>,
}

impl Bits {
    pub(crate) fn new(length: usize) -> Self {
        Self {
            bits: vec![false; length],
        }
    }

    pub(crate) fn set_range(&mut self, start: usize, end: usize, value: bool) {
        if start >= end {
            return;
        }
        if end > self.bits.len() {
            self.bits.resize(end, false);
        }
        if let Some(range) = self.bits.get_mut(start..end) {
            range.fill(value);
        }
    }

    pub(crate) fn get(&self, index: usize) -> bool {
        self.bits.get(index).copied().unwrap_or(false)
    }
}

fn slice_at(values: &[u32], index: usize) -> Result<u32, ComparisonError> {
    values
        .get(index)
        .copied()
        .ok_or(ComparisonError::DiffTooBig)
}

fn slice_at_usize(values: &[usize], index: usize) -> Result<usize, ComparisonError> {
    values
        .get(index)
        .copied()
        .ok_or(ComparisonError::DiffTooBig)
}

fn checked_index(base: usize, offset: i64) -> Result<usize, ComparisonError> {
    let offset = usize::try_from(offset).map_err(|_| ComparisonError::DiffTooBig)?;
    base.checked_add(offset).ok_or(ComparisonError::DiffTooBig)
}

fn i64_at(values: &[i64], index: i64) -> Result<i64, ComparisonError> {
    let index = usize::try_from(index).map_err(|_| ComparisonError::DiffTooBig)?;
    values
        .get(index)
        .copied()
        .ok_or(ComparisonError::DiffTooBig)
}

fn i64_set(values: &mut [i64], index: i64, value: i64) -> Result<(), ComparisonError> {
    let index = usize::try_from(index).map_err(|_| ComparisonError::DiffTooBig)?;
    let slot = values.get_mut(index).ok_or(ComparisonError::DiffTooBig)?;
    *slot = value;
    Ok(())
}

#[derive(Clone, Copy)]
struct MyersBounds {
    old_start: i64,
    old_end: i64,
    new_start: i64,
    new_end: i64,
}

pub(crate) struct Myers<'a> {
    first: &'a [u32],
    second: &'a [u32],
    start1: usize,
    count1: usize,
    start2: usize,
    count2: usize,
    changes1: &'a mut Bits,
    changes2: &'a mut Bits,
    forward: Vec<i64>,
    backward: Vec<i64>,
}

impl<'a> Myers<'a> {
    pub(crate) fn new(
        first: &'a [u32],
        second: &'a [u32],
        start1: usize,
        count1: usize,
        start2: usize,
        count2: usize,
        changes1: &'a mut Bits,
        changes2: &'a mut Bits,
    ) -> Self {
        changes1.set_range(start1, start1 + count1, true);
        changes2.set_range(start2, start2 + count2, true);
        let total = count1 + count2;
        Self {
            first,
            second,
            start1,
            count1,
            start2,
            count2,
            changes1,
            changes2,
            forward: vec![0; total + 2],
            backward: vec![0; total + 2],
        }
    }

    pub(crate) fn execute_with_threshold(&mut self) -> Result<(), ComparisonError> {
        let total = (self.count1 + self.count2) as f64;
        let threshold =
            (MYERS_BASE_THRESHOLD + 10 * (total.sqrt() as i64)).max(MYERS_BASE_THRESHOLD);
        self.execute(threshold, true)
    }

    pub(crate) fn execute(&mut self, threshold: i64, throw: bool) -> Result<(), ComparisonError> {
        if self.count1 == 0 || self.count2 == 0 {
            return Ok(());
        }
        let count1 = i64::try_from(self.count1).map_err(|_| ComparisonError::DiffTooBig)?;
        let count2 = i64::try_from(self.count2).map_err(|_| ComparisonError::DiffTooBig)?;
        self.run(
            MyersBounds {
                old_start: 0,
                old_end: count1,
                new_start: 0,
                new_end: count2,
            },
            threshold.min(count1 + count2),
            throw,
        )
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn run(
        &mut self,
        bounds: MyersBounds,
        diff_estimate: i64,
        throw: bool,
    ) -> Result<(), ComparisonError> {
        let old_start = bounds.old_start;
        let old_end = bounds.old_end;
        let new_start = bounds.new_start;
        let new_end = bounds.new_end;
        debug_assert!(old_start <= old_end && new_start <= new_end);
        if old_start < old_end && new_start < new_end {
            let old_length = old_end - old_start;
            let new_length = new_end - new_start;
            i64_set(&mut self.forward, new_length + 1, 0)?;
            i64_set(&mut self.backward, new_length + 1, 0)?;
            let half_diff = (diff_estimate + 1) / 2;
            let mut found_x = -1i64;
            let mut found_k = -1i64;
            let mut total_diff = -1i64;
            let mut found = false;
            let mut diff = 0i64;
            while diff <= half_diff {
                let left = new_length + (-diff).max(-new_length + ((diff ^ new_length) & 1));
                let right = new_length + diff.min(old_length - ((diff ^ old_length) & 1));
                let mut k = left;
                while k <= right {
                    let x_start = if k == left
                        || (k != right
                            && i64_at(&self.forward, k - 1)? < i64_at(&self.forward, k + 1)?)
                    {
                        i64_at(&self.forward, k + 1)?
                    } else {
                        i64_at(&self.forward, k - 1)? + 1
                    };
                    let y = x_start - k + new_length;
                    let x = x_start
                        + self.common_subsequence_forward(
                            old_start + x_start,
                            new_start + y,
                            (old_end - old_start - x_start).min(new_end - new_start - y),
                        )?;
                    i64_set(&mut self.forward, k, x)?;
                    k += 2;
                }
                if (old_length - new_length) % 2 != 0 {
                    let mut k = left;
                    while k <= right {
                        if old_length - (diff - 1) <= k
                            && k <= old_length + (diff - 1)
                            && i64_at(&self.forward, k)?
                                + i64_at(&self.backward, new_length + old_length - k)?
                                >= old_length
                        {
                            found_x = i64_at(&self.forward, k)?;
                            found_k = k;
                            total_diff = 2 * diff - 1;
                            found = true;
                            break;
                        }
                        k += 2;
                    }
                    if found {
                        break;
                    }
                }
                let mut k = left;
                while k <= right {
                    let x_start = if k == left
                        || (k != right
                            && i64_at(&self.backward, k - 1)? < i64_at(&self.backward, k + 1)?)
                    {
                        i64_at(&self.backward, k + 1)?
                    } else {
                        i64_at(&self.backward, k - 1)? + 1
                    };
                    let y = x_start - k + new_length;
                    let x = x_start
                        + self.common_subsequence_backward(
                            old_end - 1 - x_start,
                            new_end - 1 - y,
                            (old_end - old_start - x_start).min(new_end - new_start - y),
                        )?;
                    i64_set(&mut self.backward, k, x)?;
                    k += 2;
                }
                if (old_length - new_length) % 2 == 0 {
                    let mut k = left;
                    while k <= right {
                        if old_length - diff <= k
                            && k <= old_length + diff
                            && i64_at(&self.forward, old_length + new_length - k)?
                                + i64_at(&self.backward, k)?
                                >= old_length
                        {
                            found_x = old_length - i64_at(&self.backward, k)?;
                            found_k = old_length + new_length - k;
                            total_diff = 2 * diff;
                            found = true;
                            break;
                        }
                        k += 2;
                    }
                    if found {
                        break;
                    }
                }
                diff += 1;
            }
            if total_diff > 1 {
                let found_y = found_x - found_k + new_length;
                let old_diff = (total_diff + 1) / 2;
                if 0 < found_x && 0 < found_y {
                    self.run(
                        MyersBounds {
                            old_start,
                            old_end: old_start + found_x,
                            new_start,
                            new_end: new_start + found_y,
                        },
                        old_diff,
                        throw,
                    )?;
                }
                if old_start + found_x < old_end && new_start + found_y < new_end {
                    self.run(
                        MyersBounds {
                            old_start: old_start + found_x,
                            old_end,
                            new_start: new_start + found_y,
                            new_end,
                        },
                        total_diff - old_diff,
                        throw,
                    )?;
                }
            } else if total_diff >= 0 {
                let mut x = old_start;
                let mut y = new_start;
                while x < old_end && y < new_end {
                    let common =
                        self.common_subsequence_forward(x, y, (old_end - x).min(new_end - y))?;
                    if common > 0 {
                        let x_start =
                            usize::try_from(x).map_err(|_| ComparisonError::DiffTooBig)?;
                        let y_start =
                            usize::try_from(y).map_err(|_| ComparisonError::DiffTooBig)?;
                        let common_len =
                            usize::try_from(common).map_err(|_| ComparisonError::DiffTooBig)?;
                        self.changes1.set_range(
                            self.start1 + x_start,
                            self.start1 + x_start + common_len,
                            false,
                        );
                        self.changes2.set_range(
                            self.start2 + y_start,
                            self.start2 + y_start + common_len,
                            false,
                        );
                        x += common;
                        y += common;
                    } else if old_end - old_start > new_end - new_start {
                        x += 1;
                    } else {
                        y += 1;
                    }
                }
            } else if throw {
                return Err(ComparisonError::DiffTooBig);
            }
        }
        Ok(())
    }

    fn common_subsequence_forward(
        &self,
        old_index: i64,
        new_index: i64,
        max_length: i64,
    ) -> Result<i64, ComparisonError> {
        let count1 = i64::try_from(self.count1).map_err(|_| ComparisonError::DiffTooBig)?;
        let count2 = i64::try_from(self.count2).map_err(|_| ComparisonError::DiffTooBig)?;
        let max_length = max_length.min((count1 - old_index).min(count2 - new_index));
        let mut x = old_index;
        let mut y = new_index;
        while x - old_index < max_length && self.same_at(x, y)? {
            x += 1;
            y += 1;
        }
        Ok(x - old_index)
    }

    fn same_at(&self, x: i64, y: i64) -> Result<bool, ComparisonError> {
        let left = slice_at(self.first, checked_index(self.start1, x)?)?;
        let right = slice_at(self.second, checked_index(self.start2, y)?)?;
        Ok(left == right)
    }

    fn common_subsequence_backward(
        &self,
        old_index: i64,
        new_index: i64,
        max_length: i64,
    ) -> Result<i64, ComparisonError> {
        let max_length = max_length.min(old_index.min(new_index) + 1);
        let mut x = old_index;
        let mut y = new_index;
        while old_index - x < max_length && self.same_at(x, y)? {
            x -= 1;
            y -= 1;
        }
        Ok(old_index - x)
    }
}

pub(crate) struct UniqueMatching {
    pub(crate) first_indices: Vec<usize>,
    pub(crate) second_indices: Vec<usize>,
}

#[derive(Clone, Copy)]
struct LcsRange<'a> {
    first: &'a [u32],
    second: &'a [u32],
    start1: usize,
    count1: usize,
    start2: usize,
    count2: usize,
}

fn unique_occurrences(range: LcsRange<'_>) -> Result<HashMap<u32, i64>, ComparisonError> {
    let mut occurrences: HashMap<u32, i64> = HashMap::new();
    for index in 0..range.count1 {
        let value = slice_at(range.first, range.start1 + index)?;
        let current = occurrences.get(&value).copied().unwrap_or(0);
        if current == -1 {
            continue;
        }
        if current == 0 {
            let pos = i64::try_from(index + 1).map_err(|_| ComparisonError::DiffTooBig)?;
            occurrences.insert(value, pos);
        } else {
            occurrences.insert(value, -1);
        }
    }
    Ok(occurrences)
}

fn unique_matches(
    range: LcsRange<'_>,
    occurrences: &mut HashMap<u32, i64>,
) -> Result<(Vec<usize>, usize), ComparisonError> {
    let mut matches = vec![0usize; range.count1];
    let mut count = 0usize;
    for index in 0..range.count2 {
        let value = slice_at(range.second, range.start2 + index)?;
        let current = occurrences.get(&value).copied().unwrap_or(0);
        if current == 0 || current == -1 {
            continue;
        }
        let first_position =
            usize::try_from(current - 1).map_err(|_| ComparisonError::DiffTooBig)?;
        let matched = matches
            .get_mut(first_position)
            .ok_or(ComparisonError::DiffTooBig)?;
        if *matched == 0 {
            *matched = index + 1;
            count += 1;
        } else {
            *matched = 0;
            occurrences.insert(value, -1);
            count = count.saturating_sub(1);
        }
    }
    Ok((matches, count))
}

fn binary_search_position(
    sequence: &[usize],
    length: usize,
    match_value: usize,
) -> Result<usize, ComparisonError> {
    let mut low = 0isize;
    let mut high = length as isize - 1;
    while low <= high {
        let middle = (low + high) / 2;
        let middle_index = usize::try_from(middle).map_err(|_| ComparisonError::DiffTooBig)?;
        let sequence_value = *sequence
            .get(middle_index)
            .ok_or(ComparisonError::DiffTooBig)?;
        if sequence_value < match_value {
            low = middle + 1;
        } else {
            high = middle - 1;
        }
    }
    usize::try_from(low).map_err(|_| ComparisonError::DiffTooBig)
}

fn build_lcs_chain(
    matches: &[usize],
    count1: usize,
    count: usize,
) -> Result<(Vec<usize>, Vec<usize>), ComparisonError> {
    let mut sequence = vec![0usize; count];
    let mut last_element = vec![0usize; count];
    let mut predecessor = vec![0isize; count1];
    let mut length = 0usize;
    for index in 0..count1 {
        let match_value = *matches.get(index).ok_or(ComparisonError::DiffTooBig)?;
        if match_value == 0 {
            continue;
        }
        let position = binary_search_position(&sequence, length, match_value)?;
        let should_update = position == length
            || match_value < *sequence.get(position).ok_or(ComparisonError::DiffTooBig)?;
        if !should_update {
            continue;
        }
        *sequence
            .get_mut(position)
            .ok_or(ComparisonError::DiffTooBig)? = match_value;
        *last_element
            .get_mut(position)
            .ok_or(ComparisonError::DiffTooBig)? = index;
        let pred = if position > 0 {
            let prev = *last_element
                .get(position - 1)
                .ok_or(ComparisonError::DiffTooBig)?;
            isize::try_from(prev).map_err(|_| ComparisonError::DiffTooBig)?
        } else {
            -1
        };
        *predecessor
            .get_mut(index)
            .ok_or(ComparisonError::DiffTooBig)? = pred;
        if position == length {
            length += 1;
        }
    }
    let mut first_indices = vec![0usize; length];
    let mut second_indices = vec![0usize; length];
    let mut slot = length as isize - 1;
    let last = *last_element
        .get(length.checked_sub(1).ok_or(ComparisonError::DiffTooBig)?)
        .ok_or(ComparisonError::DiffTooBig)?;
    let mut current = isize::try_from(last).map_err(|_| ComparisonError::DiffTooBig)?;
    while current != -1 {
        let current_index = usize::try_from(current).map_err(|_| ComparisonError::DiffTooBig)?;
        let slot_index = usize::try_from(slot).map_err(|_| ComparisonError::DiffTooBig)?;
        *first_indices
            .get_mut(slot_index)
            .ok_or(ComparisonError::DiffTooBig)? = current_index;
        let match_value = *matches
            .get(current_index)
            .ok_or(ComparisonError::DiffTooBig)?;
        *second_indices
            .get_mut(slot_index)
            .ok_or(ComparisonError::DiffTooBig)? = match_value.saturating_sub(1);
        slot -= 1;
        current = *predecessor
            .get(current_index)
            .ok_or(ComparisonError::DiffTooBig)?;
    }
    Ok((first_indices, second_indices))
}

fn unique_lcs(range: LcsRange<'_>) -> Result<Option<UniqueMatching>, ComparisonError> {
    let mut occurrences = unique_occurrences(range)?;
    let (matches, count) = unique_matches(range, &mut occurrences)?;
    if count == 0 {
        return Ok(None);
    }
    let (first_indices, second_indices) = build_lcs_chain(&matches, range.count1, count)?;
    Ok(Some(UniqueMatching {
        first_indices,
        second_indices,
    }))
}

pub(crate) struct Patience<'a> {
    first: &'a [u32],
    second: &'a [u32],
    count1: usize,
    count2: usize,
    pub(crate) changes1: Bits,
    pub(crate) changes2: Bits,
}

impl<'a> Patience<'a> {
    pub(crate) fn new(first: &'a [u32], second: &'a [u32]) -> Self {
        Self {
            first,
            second,
            count1: first.len(),
            count2: second.len(),
            changes1: Bits::default(),
            changes2: Bits::default(),
        }
    }

    pub(crate) fn execute(&mut self, fail_on_small_reduction: bool) -> Result<(), ComparisonError> {
        let counter = if fail_on_small_reduction { 2 } else { -1 };
        let range = LcsRange {
            first: self.first,
            second: self.second,
            start1: 0,
            count1: self.count1,
            start2: 0,
            count2: self.count2,
        };
        self.run(range, counter)
    }

    fn check_reduction(&self, count1: usize, count2: usize) -> Result<(), ComparisonError> {
        if count1 * 2 < self.count1 {
            return Ok(());
        }
        if count2 * 2 < self.count2 {
            return Ok(());
        }
        Err(ComparisonError::DiffTooBig)
    }

    fn add_change(&mut self, start1: usize, count1: usize, start2: usize, count2: usize) {
        self.changes1.set_range(start1, start1 + count1, true);
        self.changes2.set_range(start2, start2 + count2, true);
    }

    fn common_prefix(&self, range: LcsRange<'_>) -> Result<usize, ComparisonError> {
        let mut start_offset = 0;
        for index in 0..range.count1.min(range.count2) {
            let left = slice_at(self.first, range.start1 + index)?;
            let right = slice_at(self.second, range.start2 + index)?;
            if left != right {
                break;
            }
            start_offset += 1;
        }
        Ok(start_offset)
    }

    fn common_suffix(&self, range: LcsRange<'_>) -> Result<usize, ComparisonError> {
        let mut end_offset = 0;
        for index in 1..=range.count1.min(range.count2) {
            let left = slice_at(self.first, range.start1 + range.count1 - index)?;
            let right = slice_at(self.second, range.start2 + range.count2 - index)?;
            if left != right {
                break;
            }
            end_offset += 1;
        }
        Ok(end_offset)
    }

    fn trim_common_edges(&self, range: LcsRange<'_>) -> Result<LcsRange<'_>, ComparisonError> {
        let start_offset = self.common_prefix(range)?;
        let start1 = range.start1 + start_offset;
        let start2 = range.start2 + start_offset;
        let count1 = range.count1 - start_offset;
        let count2 = range.count2 - start_offset;
        let end_offset = self.common_suffix(LcsRange {
            first: range.first,
            second: range.second,
            start1,
            count1,
            start2,
            count2,
        })?;
        Ok(LcsRange {
            first: self.first,
            second: self.second,
            start1,
            count1: count1 - end_offset,
            start2,
            count2: count2 - end_offset,
        })
    }

    fn run(&mut self, range: LcsRange<'_>, counter: i64) -> Result<(), ComparisonError> {
        if range.count1 == 0 && range.count2 == 0 {
            return Ok(());
        }
        if range.count1 == 0 || range.count2 == 0 {
            self.add_change(range.start1, range.count1, range.start2, range.count2);
            return Ok(());
        }
        let range = self.trim_common_edges(range)?;
        if range.count1 == 0 || range.count2 == 0 {
            self.add_change(range.start1, range.count1, range.start2, range.count2);
            return Ok(());
        }
        if counter == 0 {
            self.check_reduction(range.count1, range.count2)?;
        }
        let counter = (counter - 1).max(-1);
        let matching = unique_lcs(range)?;
        let Some(matching) = matching else {
            if counter >= 0 {
                self.check_reduction(range.count1, range.count2)?;
            }
            let threshold =
                MYERS_BASE_THRESHOLD + 10 * ((range.count1 + range.count2) as f64).sqrt() as i64;
            let mut myers = Myers::new(
                self.first,
                self.second,
                range.start1,
                range.count1,
                range.start2,
                range.count2,
                &mut self.changes1,
                &mut self.changes2,
            );
            return myers.execute(threshold, false);
        };
        let start1 = range.start1;
        let count1 = range.count1;
        let start2 = range.start2;
        let count2 = range.count2;
        let matched = matching.first_indices.len();
        let first_count1 = slice_at_usize(&matching.first_indices, 0)?;
        let first_count2 = slice_at_usize(&matching.second_indices, 0)?;
        self.run(
            LcsRange {
                first: self.first,
                second: self.second,
                start1,
                count1: first_count1,
                start2,
                count2: first_count2,
            },
            counter,
        )?;
        for index in 1..matched {
            let next_start1 = slice_at_usize(&matching.first_indices, index - 1)? + 1;
            let next_start2 = slice_at_usize(&matching.second_indices, index - 1)? + 1;
            let gap1 = slice_at_usize(&matching.first_indices, index)? - next_start1;
            let gap2 = slice_at_usize(&matching.second_indices, index)? - next_start2;
            if gap1 > 0 || gap2 > 0 {
                self.run(
                    LcsRange {
                        first: self.first,
                        second: self.second,
                        start1: start1 + next_start1,
                        count1: gap1,
                        start2: start2 + next_start2,
                        count2: gap2,
                    },
                    counter,
                )?;
            }
        }
        let last_first = slice_at_usize(&matching.first_indices, matched - 1)?;
        let (tail_start1, tail_count1) = if last_first == count1 - 1 {
            (count1 - 1, 0)
        } else {
            let tail_start = last_first + 1;
            (tail_start, count1 - tail_start)
        };
        let last_second = slice_at_usize(&matching.second_indices, matched - 1)?;
        let (tail_start2, tail_count2) = if last_second == count2 - 1 {
            (count2 - 1, 0)
        } else {
            let tail_start = last_second + 1;
            (tail_start, count2 - tail_start)
        };
        self.run(
            LcsRange {
                first: self.first,
                second: self.second,
                start1: start1 + tail_start1,
                count1: tail_count1,
                start2: start2 + tail_start2,
                count2: tail_count2,
            },
            counter,
        )
    }
}
