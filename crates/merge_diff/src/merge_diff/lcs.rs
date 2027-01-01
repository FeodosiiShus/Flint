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

#[derive(Clone, Copy)]
struct MyersMiddle {
    x: i64,
    k: i64,
    total_diff: i64,
}

#[derive(Clone, Copy)]
struct MyersWindow {
    left: i64,
    right: i64,
    diff: i64,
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

    fn run(
        &mut self,
        bounds: MyersBounds,
        diff_estimate: i64,
        throw: bool,
    ) -> Result<(), ComparisonError> {
        if bounds.old_start >= bounds.old_end || bounds.new_start >= bounds.new_end {
            return Ok(());
        }
        self.init_search(bounds)?;
        let search = self.find_middle(bounds, diff_estimate)?;
        self.finish_search(bounds, search, throw)
    }

    fn init_search(&mut self, bounds: MyersBounds) -> Result<(), ComparisonError> {
        let new_length = bounds.new_end - bounds.new_start;
        i64_set(&mut self.forward, new_length + 1, 0)?;
        i64_set(&mut self.backward, new_length + 1, 0)?;
        Ok(())
    }

    fn finish_search(
        &mut self,
        bounds: MyersBounds,
        search: Option<MyersMiddle>,
        throw: bool,
    ) -> Result<(), ComparisonError> {
        match search {
            Some(found) => self.apply_found(bounds, found, throw),
            None if throw => Err(ComparisonError::DiffTooBig),
            None => Ok(()),
        }
    }

    fn find_middle(
        &mut self,
        bounds: MyersBounds,
        diff_estimate: i64,
    ) -> Result<Option<MyersMiddle>, ComparisonError> {
        let old_length = bounds.old_end - bounds.old_start;
        let new_length = bounds.new_end - bounds.new_start;
        let half_diff = (diff_estimate + 1) / 2;
        let mut diff = 0i64;
        while diff <= half_diff {
            let window = MyersWindow {
                left: new_length + (-diff).max(-new_length + ((diff ^ new_length) & 1)),
                right: new_length + diff.min(old_length - ((diff ^ old_length) & 1)),
                diff,
            };
            let lengths = (old_length, new_length);
            self.scan_forward(bounds, window)?;
            if let Some(found) = self.forward_hit(lengths, window)? {
                return Ok(Some(found));
            }
            self.scan_backward(bounds, window)?;
            if let Some(found) = self.backward_hit(lengths, window)? {
                return Ok(Some(found));
            }
            diff += 1;
        }
        Ok(None)
    }

    fn scan_forward(
        &mut self,
        bounds: MyersBounds,
        window: MyersWindow,
    ) -> Result<(), ComparisonError> {
        let new_length = bounds.new_end - bounds.new_start;
        let mut k = window.left;
        while k <= window.right {
            let x_start = self.forward_x_start(k, window.left, window.right)?;
            let y = x_start - k + new_length;
            let x = x_start
                + self.common_subsequence_forward(
                    bounds.old_start + x_start,
                    bounds.new_start + y,
                    (bounds.old_end - bounds.old_start - x_start)
                        .min(bounds.new_end - bounds.new_start - y),
                )?;
            i64_set(&mut self.forward, k, x)?;
            k += 2;
        }
        Ok(())
    }

    fn forward_x_start(&self, k: i64, left: i64, right: i64) -> Result<i64, ComparisonError> {
        let use_next = k == left
            || (k != right && i64_at(&self.forward, k - 1)? < i64_at(&self.forward, k + 1)?);
        if use_next {
            i64_at(&self.forward, k + 1)
        } else {
            Ok(i64_at(&self.forward, k - 1)? + 1)
        }
    }

    fn forward_hit(
        &self,
        lengths: (i64, i64),
        window: MyersWindow,
    ) -> Result<Option<MyersMiddle>, ComparisonError> {
        let (old_length, new_length) = lengths;
        if (old_length - new_length) % 2 == 0 {
            return Ok(None);
        }
        let mut k = window.left;
        while k <= window.right {
            if self.forward_hit_at(lengths, window.diff, k)? {
                return Ok(Some(MyersMiddle {
                    x: i64_at(&self.forward, k)?,
                    k,
                    total_diff: 2 * window.diff - 1,
                }));
            }
            k += 2;
        }
        Ok(None)
    }

    fn forward_hit_at(
        &self,
        lengths: (i64, i64),
        diff: i64,
        k: i64,
    ) -> Result<bool, ComparisonError> {
        let (old_length, new_length) = lengths;
        let in_range = old_length - (diff - 1) <= k && k <= old_length + (diff - 1);
        Ok(in_range
            && i64_at(&self.forward, k)? + i64_at(&self.backward, new_length + old_length - k)?
                >= old_length)
    }

    fn scan_backward(
        &mut self,
        bounds: MyersBounds,
        window: MyersWindow,
    ) -> Result<(), ComparisonError> {
        let new_length = bounds.new_end - bounds.new_start;
        let mut k = window.left;
        while k <= window.right {
            let x_start = self.backward_x_start(k, window.left, window.right)?;
            let y = x_start - k + new_length;
            let x = x_start
                + self.common_subsequence_backward(
                    bounds.old_end - 1 - x_start,
                    bounds.new_end - 1 - y,
                    (bounds.old_end - bounds.old_start - x_start)
                        .min(bounds.new_end - bounds.new_start - y),
                )?;
            i64_set(&mut self.backward, k, x)?;
            k += 2;
        }
        Ok(())
    }

    fn backward_x_start(&self, k: i64, left: i64, right: i64) -> Result<i64, ComparisonError> {
        let use_next = k == left
            || (k != right && i64_at(&self.backward, k - 1)? < i64_at(&self.backward, k + 1)?);
        if use_next {
            i64_at(&self.backward, k + 1)
        } else {
            Ok(i64_at(&self.backward, k - 1)? + 1)
        }
    }

    fn backward_hit(
        &self,
        lengths: (i64, i64),
        window: MyersWindow,
    ) -> Result<Option<MyersMiddle>, ComparisonError> {
        let (old_length, new_length) = lengths;
        if (old_length - new_length) % 2 != 0 {
            return Ok(None);
        }
        let mut k = window.left;
        while k <= window.right {
            if self.backward_hit_at(lengths, window.diff, k)? {
                return Ok(Some(MyersMiddle {
                    x: old_length - i64_at(&self.backward, k)?,
                    k: old_length + new_length - k,
                    total_diff: 2 * window.diff,
                }));
            }
            k += 2;
        }
        Ok(None)
    }

    fn backward_hit_at(
        &self,
        lengths: (i64, i64),
        diff: i64,
        k: i64,
    ) -> Result<bool, ComparisonError> {
        let (old_length, new_length) = lengths;
        let in_range = old_length - diff <= k && k <= old_length + diff;
        Ok(in_range
            && i64_at(&self.forward, old_length + new_length - k)? + i64_at(&self.backward, k)?
                >= old_length)
    }

    fn apply_found(
        &mut self,
        bounds: MyersBounds,
        found: MyersMiddle,
        throw: bool,
    ) -> Result<(), ComparisonError> {
        if found.total_diff > 1 {
            return self.apply_split(bounds, found, throw);
        }
        self.mark_linear(bounds)
    }

    fn apply_split(
        &mut self,
        bounds: MyersBounds,
        found: MyersMiddle,
        throw: bool,
    ) -> Result<(), ComparisonError> {
        let new_length = bounds.new_end - bounds.new_start;
        let found_y = found.x - found.k + new_length;
        let old_diff = (found.total_diff + 1) / 2;
        if 0 < found.x && 0 < found_y {
            self.run(
                MyersBounds {
                    old_start: bounds.old_start,
                    old_end: bounds.old_start + found.x,
                    new_start: bounds.new_start,
                    new_end: bounds.new_start + found_y,
                },
                old_diff,
                throw,
            )?;
        }
        if bounds.old_start + found.x < bounds.old_end
            && bounds.new_start + found_y < bounds.new_end
        {
            self.run(
                MyersBounds {
                    old_start: bounds.old_start + found.x,
                    old_end: bounds.old_end,
                    new_start: bounds.new_start + found_y,
                    new_end: bounds.new_end,
                },
                found.total_diff - old_diff,
                throw,
            )?;
        }
        Ok(())
    }

    fn mark_linear(&mut self, bounds: MyersBounds) -> Result<(), ComparisonError> {
        let mut x = bounds.old_start;
        let mut y = bounds.new_start;
        while x < bounds.old_end && y < bounds.new_end {
            let common = self.common_subsequence_forward(
                x,
                y,
                (bounds.old_end - x).min(bounds.new_end - y),
            )?;
            if common > 0 {
                self.mark_common(x, y, common)?;
                x += common;
                y += common;
            } else if bounds.old_end - bounds.old_start > bounds.new_end - bounds.new_start {
                x += 1;
            } else {
                y += 1;
            }
        }
        Ok(())
    }

    fn mark_common(&mut self, x: i64, y: i64, common: i64) -> Result<(), ComparisonError> {
        let x_start = usize::try_from(x).map_err(|_| ComparisonError::DiffTooBig)?;
        let y_start = usize::try_from(y).map_err(|_| ComparisonError::DiffTooBig)?;
        let common_len = usize::try_from(common).map_err(|_| ComparisonError::DiffTooBig)?;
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

struct ChainState {
    sequence: Vec<usize>,
    last_element: Vec<usize>,
    predecessor: Vec<isize>,
    length: usize,
}

impl ChainState {
    fn new(count: usize, count1: usize) -> Self {
        Self {
            sequence: vec![0usize; count],
            last_element: vec![0usize; count],
            predecessor: vec![0isize; count1],
            length: 0,
        }
    }

    fn extend(&mut self, match_value: usize, index: usize) -> Result<(), ComparisonError> {
        let position = binary_search_position(&self.sequence, self.length, match_value)?;
        if !self.can_update(position, match_value)? {
            return Ok(());
        }
        self.record_match(position, index, match_value)?;
        if position == self.length {
            self.length += 1;
        }
        Ok(())
    }

    fn can_update(&self, position: usize, match_value: usize) -> Result<bool, ComparisonError> {
        if position == self.length {
            return Ok(true);
        }
        let current = *self
            .sequence
            .get(position)
            .ok_or(ComparisonError::DiffTooBig)?;
        Ok(match_value < current)
    }

    fn record_match(
        &mut self,
        position: usize,
        index: usize,
        match_value: usize,
    ) -> Result<(), ComparisonError> {
        *self
            .sequence
            .get_mut(position)
            .ok_or(ComparisonError::DiffTooBig)? = match_value;
        *self
            .last_element
            .get_mut(position)
            .ok_or(ComparisonError::DiffTooBig)? = index;
        let pred = self.pred(position)?;
        *self
            .predecessor
            .get_mut(index)
            .ok_or(ComparisonError::DiffTooBig)? = pred;
        Ok(())
    }

    fn pred(&self, position: usize) -> Result<isize, ComparisonError> {
        if position == 0 {
            return Ok(-1);
        }
        let prev = *self
            .last_element
            .get(position - 1)
            .ok_or(ComparisonError::DiffTooBig)?;
        isize::try_from(prev).map_err(|_| ComparisonError::DiffTooBig)
    }

    fn collect(self, matches: &[usize]) -> Result<(Vec<usize>, Vec<usize>), ComparisonError> {
        let mut first_indices = vec![0usize; self.length];
        let mut second_indices = vec![0usize; self.length];
        let Some(current) = self.start_index()? else {
            return Ok((first_indices, second_indices));
        };
        fill_chain(ChainFill {
            matches,
            predecessor: &self.predecessor,
            first_indices: &mut first_indices,
            second_indices: &mut second_indices,
            current,
            slot: self.length,
        })?;
        Ok((first_indices, second_indices))
    }

    fn start_index(&self) -> Result<Option<isize>, ComparisonError> {
        if self.length == 0 {
            return Ok(None);
        }
        let last = *self
            .last_element
            .get(self.length - 1)
            .ok_or(ComparisonError::DiffTooBig)?;
        Ok(Some(
            isize::try_from(last).map_err(|_| ComparisonError::DiffTooBig)?,
        ))
    }
}

struct ChainFill<'b> {
    matches: &'b [usize],
    predecessor: &'b [isize],
    first_indices: &'b mut [usize],
    second_indices: &'b mut [usize],
    current: isize,
    slot: usize,
}

fn fill_chain(mut fill: ChainFill<'_>) -> Result<(), ComparisonError> {
    while fill.current != -1 {
        fill.slot = fill
            .slot
            .checked_sub(1)
            .ok_or(ComparisonError::DiffTooBig)?;
        let current_index =
            usize::try_from(fill.current).map_err(|_| ComparisonError::DiffTooBig)?;
        let match_value = *fill
            .matches
            .get(current_index)
            .ok_or(ComparisonError::DiffTooBig)?;
        *fill
            .first_indices
            .get_mut(fill.slot)
            .ok_or(ComparisonError::DiffTooBig)? = current_index;
        *fill
            .second_indices
            .get_mut(fill.slot)
            .ok_or(ComparisonError::DiffTooBig)? = match_value.saturating_sub(1);
        fill.current = *fill
            .predecessor
            .get(current_index)
            .ok_or(ComparisonError::DiffTooBig)?;
    }
    Ok(())
}
fn build_lcs_chain(
    matches: &[usize],
    count1: usize,
    count: usize,
) -> Result<(Vec<usize>, Vec<usize>), ComparisonError> {
    let mut state = ChainState::new(count, count1);
    for index in 0..count1 {
        let match_value = *matches.get(index).ok_or(ComparisonError::DiffTooBig)?;
        if match_value != 0 {
            state.extend(match_value, index)?;
        }
    }
    state.collect(matches)
}

fn gap_range<'range>(
    range: LcsRange<'range>,
    matching: &UniqueMatching,
    index: usize,
) -> Result<LcsRange<'range>, ComparisonError> {
    let next_start1 = slice_at_usize(&matching.first_indices, index - 1)? + 1;
    let next_start2 = slice_at_usize(&matching.second_indices, index - 1)? + 1;
    let gap1 = slice_at_usize(&matching.first_indices, index)? - next_start1;
    let gap2 = slice_at_usize(&matching.second_indices, index)? - next_start2;
    Ok(LcsRange {
        first: range.first,
        second: range.second,
        start1: range.start1 + next_start1,
        count1: gap1,
        start2: range.start2 + next_start2,
        count2: gap2,
    })
}
fn tail_segment(total: usize, last: usize) -> (usize, usize) {
    if last == total - 1 {
        return (total - 1, 0);
    }
    let tail_start = last + 1;
    (tail_start, total - tail_start)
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

    fn trim_common_edges(&self, range: LcsRange<'_>) -> Result<LcsRange<'a>, ComparisonError> {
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
        if self.apply_trivial(range)? {
            return Ok(());
        }
        let trimmed = self.trim_common_edges(range)?;
        if self.apply_trivial(trimmed)? {
            return Ok(());
        }
        self.run_nontrivial(trimmed, counter)
    }

    fn apply_trivial(&mut self, range: LcsRange<'_>) -> Result<bool, ComparisonError> {
        if range.count1 == 0 && range.count2 == 0 {
            return Ok(true);
        }
        if range.count1 == 0 || range.count2 == 0 {
            self.add_change(range.start1, range.count1, range.start2, range.count2);
            return Ok(true);
        }
        Ok(false)
    }

    fn run_nontrivial(&mut self, range: LcsRange<'_>, counter: i64) -> Result<(), ComparisonError> {
        if counter == 0 {
            self.check_reduction(range.count1, range.count2)?;
        }
        let counter = (counter - 1).max(-1);
        let matching = unique_lcs(range)?;
        match matching {
            Some(matching) => self.run_matching(range, &matching, counter),
            None => self.run_myers(range, counter),
        }
    }

    fn run_myers(&mut self, range: LcsRange<'_>, counter: i64) -> Result<(), ComparisonError> {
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
        myers.execute(threshold, false)
    }

    fn run_matching(
        &mut self,
        range: LcsRange<'_>,
        matching: &UniqueMatching,
        counter: i64,
    ) -> Result<(), ComparisonError> {
        let first_count1 = slice_at_usize(&matching.first_indices, 0)?;
        let first_count2 = slice_at_usize(&matching.second_indices, 0)?;
        self.run(
            LcsRange {
                first: self.first,
                second: self.second,
                start1: range.start1,
                count1: first_count1,
                start2: range.start2,
                count2: first_count2,
            },
            counter,
        )?;
        self.run_gaps(range, matching, counter)?;
        self.run_tail(range, matching, counter)
    }

    fn run_gaps(
        &mut self,
        range: LcsRange<'_>,
        matching: &UniqueMatching,
        counter: i64,
    ) -> Result<(), ComparisonError> {
        let matched = matching.first_indices.len();
        for index in 1..matched {
            let gap = gap_range(range, matching, index)?;
            if gap.count1 != 0 || gap.count2 != 0 {
                self.run(gap, counter)?;
            }
        }
        Ok(())
    }

    fn run_tail(
        &mut self,
        range: LcsRange<'_>,
        matching: &UniqueMatching,
        counter: i64,
    ) -> Result<(), ComparisonError> {
        let matched = matching.first_indices.len();
        let last_first = slice_at_usize(&matching.first_indices, matched - 1)?;
        let (tail_start1, tail_count1) = tail_segment(range.count1, last_first);
        let last_second = slice_at_usize(&matching.second_indices, matched - 1)?;
        let (tail_start2, tail_count2) = tail_segment(range.count2, last_second);
        self.run(
            LcsRange {
                first: self.first,
                second: self.second,
                start1: range.start1 + tail_start1,
                count1: tail_count1,
                start2: range.start2 + tail_start2,
                count2: tail_count2,
            },
            counter,
        )
    }
}
