use crate::ComparisonError;
use crate::unique_lcs::{UniqueInput, UniqueMatching, unique_lcs};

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
        for slot in self.bits.iter_mut().skip(start).take(end - start) {
            *slot = value;
        }
    }

    pub(crate) fn get(&self, index: usize) -> bool {
        self.bits.get(index).copied().unwrap_or(false)
    }
}

fn at(values: &[i64], index: i64) -> Option<i64> {
    let position = usize::try_from(index).ok()?;
    values.get(position).copied()
}

fn set_at(values: &mut [i64], index: i64, value: i64) -> Option<()> {
    *values.get_mut(usize::try_from(index).ok()?)? = value;
    Some(())
}

fn element_at(values: &[u32], start: usize, index: i64) -> Option<u32> {
    values
        .get(start.checked_add(usize::try_from(index).ok()?)?)
        .copied()
}

#[derive(Clone, Copy)]
struct MyersRun {
    old_start: i64,
    old_end: i64,
    new_start: i64,
    new_end: i64,
    diff_estimate: i64,
    throw: bool,
}

impl MyersRun {
    fn old_length(self) -> i64 {
        self.old_end - self.old_start
    }

    fn new_length(self) -> i64 {
        self.new_end - self.new_start
    }
}

struct SweepInput {
    run: MyersRun,
    left: i64,
    right: i64,
    forward: bool,
}

struct DiagonalStart {
    k: i64,
    left: i64,
    right: i64,
}

fn diagonal_start(values: &[i64], input: DiagonalStart) -> Option<i64> {
    if input.k == input.left
        || (input.k != input.right && at(values, input.k - 1)? < at(values, input.k + 1)?)
    {
        at(values, input.k + 1)
    } else {
        at(values, input.k - 1).map(|value| value + 1)
    }
}

struct MeetInput {
    run: MyersRun,
    left: i64,
    right: i64,
    diff: i64,
    odd: bool,
}

struct Meet {
    found_x: i64,
    found_k: i64,
    total_diff: i64,
}

fn sweep_bounds(run: MyersRun, diff: i64) -> (i64, i64) {
    let left = run.new_length() + (-diff).max(-run.new_length() + ((diff ^ run.new_length()) & 1));
    let right = run.new_length() + diff.min(run.old_length() - ((diff ^ run.old_length()) & 1));
    (left, right)
}

fn meet_window(input: &MeetInput) -> (i64, i64) {
    let offset = if input.odd {
        input.diff - 1
    } else {
        input.diff
    };
    (
        input.run.old_length() - offset,
        input.run.old_length() + offset,
    )
}

struct FinishInput {
    run: MyersRun,
    found_x: i64,
    found_k: i64,
    total_diff: i64,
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
        let count1 = self.count1 as i64;
        let count2 = self.count2 as i64;
        self.run(MyersRun {
            old_start: 0,
            old_end: count1,
            new_start: 0,
            new_end: count2,
            diff_estimate: threshold.min(count1 + count2),
            throw,
        })
    }

    fn run(&mut self, run: MyersRun) -> Result<(), ComparisonError> {
        debug_assert!(run.old_start <= run.old_end && run.new_start <= run.new_end);
        if run.old_start >= run.old_end || run.new_start >= run.new_end {
            return Ok(());
        }
        self.seed(run)?;
        let half_diff = (run.diff_estimate + 1) / 2;
        let mut found = None;
        let mut diff = 0i64;
        while diff <= half_diff && found.is_none() {
            found = self.step(run, diff)?;
            diff += 1;
        }
        let meet = found.unwrap_or(Meet {
            found_x: -1,
            found_k: -1,
            total_diff: -1,
        });
        self.finish(FinishInput {
            run,
            found_x: meet.found_x,
            found_k: meet.found_k,
            total_diff: meet.total_diff,
        })
    }

    fn seed(&mut self, run: MyersRun) -> Result<(), ComparisonError> {
        set_at(&mut self.forward, run.new_length() + 1, 0).ok_or(ComparisonError::DiffTooBig)?;
        set_at(&mut self.backward, run.new_length() + 1, 0).ok_or(ComparisonError::DiffTooBig)?;
        Ok(())
    }

    fn step(&mut self, run: MyersRun, diff: i64) -> Result<Option<Meet>, ComparisonError> {
        let (left, right) = sweep_bounds(run, diff);
        self.sweep(SweepInput {
            run,
            left,
            right,
            forward: true,
        })?;
        let odd = run.old_length() - run.new_length();
        if odd % 2 != 0 {
            let meet = self.check_meet(MeetInput {
                run,
                left,
                right,
                diff,
                odd: true,
            });
            if meet.is_some() {
                return Ok(meet);
            }
        }
        self.sweep(SweepInput {
            run,
            left,
            right,
            forward: false,
        })?;
        if odd % 2 == 0 {
            return Ok(self.check_meet(MeetInput {
                run,
                left,
                right,
                diff,
                odd: false,
            }));
        }
        Ok(None)
    }

    fn sweep(&mut self, input: SweepInput) -> Result<(), ComparisonError> {
        let mut k = input.left;
        while k <= input.right {
            let x_start = self.diagonal(&input, k)?;
            let common = self.common_for(&input, k, x_start);
            self.store_diagonal(input.forward, k, x_start + common)?;
            k += 2;
        }
        Ok(())
    }

    fn diagonal(&self, input: &SweepInput, k: i64) -> Result<i64, ComparisonError> {
        let values = if input.forward {
            &self.forward
        } else {
            &self.backward
        };
        diagonal_start(
            values,
            DiagonalStart {
                k,
                left: input.left,
                right: input.right,
            },
        )
        .ok_or(ComparisonError::DiffTooBig)
    }

    fn common_for(&self, input: &SweepInput, k: i64, x_start: i64) -> i64 {
        let y = x_start - k + input.run.new_length();
        let limit = (input.run.old_end - input.run.old_start - x_start)
            .min(input.run.new_end - input.run.new_start - y);
        if input.forward {
            self.common_subsequence_forward(
                input.run.old_start + x_start,
                input.run.new_start + y,
                limit,
            )
        } else {
            self.common_subsequence_backward(
                input.run.old_end - 1 - x_start,
                input.run.new_end - 1 - y,
                limit,
            )
        }
    }

    fn store_diagonal(&mut self, forward: bool, k: i64, value: i64) -> Result<(), ComparisonError> {
        let stored = if forward {
            set_at(&mut self.forward, k, value)
        } else {
            set_at(&mut self.backward, k, value)
        };
        stored.ok_or(ComparisonError::DiffTooBig)
    }

    fn check_meet(&self, input: MeetInput) -> Option<Meet> {
        let (low, high) = meet_window(&input);
        let mut k = input.left;
        while k <= input.right {
            if low <= k && k <= high {
                if let Some(meet) = self.meet_at(&input, k) {
                    return Some(meet);
                }
            }
            k += 2;
        }
        None
    }

    fn meet_at(&self, input: &MeetInput, k: i64) -> Option<Meet> {
        let run = input.run;
        let backward_index = if input.odd {
            run.new_length() + run.old_length() - k
        } else {
            k
        };
        let forward_index = if input.odd {
            k
        } else {
            run.old_length() + run.new_length() - k
        };
        // odd: forward[k] + backward[new+old-k]; even: forward[old+new-k] + backward[k].
        let forward = at(&self.forward, forward_index)?;
        let backward = at(&self.backward, backward_index)?;
        if forward + backward < run.old_length() {
            return None;
        }
        Some(if input.odd {
            Meet {
                found_x: forward,
                found_k: k,
                total_diff: 2 * input.diff - 1,
            }
        } else {
            Meet {
                found_x: run.old_length() - backward,
                found_k: run.old_length() + run.new_length() - k,
                total_diff: 2 * input.diff,
            }
        })
    }

    fn finish(&mut self, input: FinishInput) -> Result<(), ComparisonError> {
        if input.total_diff > 1 {
            return self.recurse(input);
        }
        if input.total_diff >= 0 {
            return self.greedy_finish(input.run);
        }
        if input.run.throw {
            return Err(ComparisonError::DiffTooBig);
        }
        Ok(())
    }

    fn recurse(&mut self, input: FinishInput) -> Result<(), ComparisonError> {
        let run = input.run;
        let found_y = input.found_x - input.found_k + run.new_length();
        let old_diff = (input.total_diff + 1) / 2;
        if 0 < input.found_x && 0 < found_y {
            self.run(MyersRun {
                old_start: run.old_start,
                old_end: run.old_start + input.found_x,
                new_start: run.new_start,
                new_end: run.new_start + found_y,
                diff_estimate: old_diff,
                throw: run.throw,
            })?;
        }
        if run.old_start + input.found_x < run.old_end && run.new_start + found_y < run.new_end {
            self.run(MyersRun {
                old_start: run.old_start + input.found_x,
                old_end: run.old_end,
                new_start: run.new_start + found_y,
                new_end: run.new_end,
                diff_estimate: input.total_diff - old_diff,
                throw: run.throw,
            })?;
        }
        Ok(())
    }

    fn greedy_finish(&mut self, run: MyersRun) -> Result<(), ComparisonError> {
        let mut x = run.old_start;
        let mut y = run.new_start;
        while x < run.old_end && y < run.new_end {
            let common =
                self.common_subsequence_forward(x, y, (run.old_end - x).min(run.new_end - y));
            if common > 0 {
                self.changes1.set_range(
                    self.start1 + x as usize,
                    self.start1 + (x + common) as usize,
                    false,
                );
                self.changes2.set_range(
                    self.start2 + y as usize,
                    self.start2 + (y + common) as usize,
                    false,
                );
                x += common;
                y += common;
            } else if run.old_end - run.old_start > run.new_end - run.new_start {
                x += 1;
            } else {
                y += 1;
            }
        }
        Ok(())
    }

    fn common_subsequence_forward(&self, old_index: i64, new_index: i64, max_length: i64) -> i64 {
        let max_length = max_length.min(
            (self.count1 as i64)
                .saturating_sub(old_index)
                .min((self.count2 as i64).saturating_sub(new_index)),
        );
        let mut x = old_index;
        let mut y = new_index;
        while x - old_index < max_length {
            let (Some(first), Some(second)) = (
                element_at(self.first, self.start1, x),
                element_at(self.second, self.start2, y),
            ) else {
                break;
            };
            if first != second {
                break;
            }
            x += 1;
            y += 1;
        }
        x - old_index
    }

    fn common_subsequence_backward(&self, old_index: i64, new_index: i64, max_length: i64) -> i64 {
        let max_length = max_length.min(old_index.min(new_index).saturating_add(1));
        let mut x = old_index;
        let mut y = new_index;
        while old_index - x < max_length {
            let (Some(first), Some(second)) = (
                element_at(self.first, self.start1, x),
                element_at(self.second, self.start2, y),
            ) else {
                break;
            };
            if first != second {
                break;
            }
            x -= 1;
            y -= 1;
        }
        old_index - x
    }
}

pub(crate) struct Patience<'a> {
    first: &'a [u32],
    second: &'a [u32],
    count1: usize,
    count2: usize,
    pub(crate) changes1: Bits,
    pub(crate) changes2: Bits,
}

#[derive(Clone, Copy)]
struct PatienceRange {
    start1: usize,
    count1: usize,
    start2: usize,
    count2: usize,
}

struct TrimInput<'a> {
    first: &'a [u32],
    second: &'a [u32],
    range: PatienceRange,
}

fn slice_range(values: &[u32], start: usize, count: usize) -> Option<&[u32]> {
    values.get(start..start.checked_add(count)?)
}

fn trim_prefix(input: TrimInput<'_>) -> Option<PatienceRange> {
    let range = input.range;
    let first = slice_range(input.first, range.start1, range.count1)?;
    let second = slice_range(input.second, range.start2, range.count2)?;
    let offset = first
        .iter()
        .zip(second.iter())
        .take_while(|(left, right)| left == right)
        .count();
    Some(PatienceRange {
        start1: range.start1.checked_add(offset)?,
        count1: range.count1.checked_sub(offset)?,
        start2: range.start2.checked_add(offset)?,
        count2: range.count2.checked_sub(offset)?,
    })
}

fn trim_suffix(input: TrimInput<'_>) -> Option<PatienceRange> {
    let range = input.range;
    let first = slice_range(input.first, range.start1, range.count1)?;
    let second = slice_range(input.second, range.start2, range.count2)?;
    let offset = first
        .iter()
        .rev()
        .zip(second.iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    Some(PatienceRange {
        start1: range.start1,
        count1: range.count1.checked_sub(offset)?,
        start2: range.start2,
        count2: range.count2.checked_sub(offset)?,
    })
}

fn tail_start_count(count: usize, last: usize) -> Option<(usize, usize)> {
    if Some(last) == count.checked_sub(1) {
        return Some((last, 0));
    }
    let start = last.checked_add(1)?;
    Some((start, count.checked_sub(start)?))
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
        self.run(
            PatienceRange {
                start1: 0,
                count1: self.count1,
                start2: 0,
                count2: self.count2,
            },
            counter,
        )
    }

    fn check_reduction(&self, range: PatienceRange) -> Result<(), ComparisonError> {
        if range.count1 * 2 < self.count1 {
            return Ok(());
        }
        if range.count2 * 2 < self.count2 {
            return Ok(());
        }
        Err(ComparisonError::DiffTooBig)
    }

    fn add_change(&mut self, range: PatienceRange) {
        self.changes1
            .set_range(range.start1, range.start1 + range.count1, true);
        self.changes2
            .set_range(range.start2, range.start2 + range.count2, true);
    }

    fn trim_range(&mut self, range: PatienceRange) -> Result<PatienceRange, ComparisonError> {
        let prefixed = trim_prefix(TrimInput {
            first: self.first,
            second: self.second,
            range,
        })
        .ok_or(ComparisonError::DiffTooBig)?;
        if prefixed.count1 == 0 || prefixed.count2 == 0 {
            self.add_change(prefixed);
            return Ok(self.empty_range());
        }
        let trimmed = trim_suffix(TrimInput {
            first: self.first,
            second: self.second,
            range: prefixed,
        })
        .ok_or(ComparisonError::DiffTooBig)?;
        if trimmed.count1 == 0 || trimmed.count2 == 0 {
            self.add_change(trimmed);
            return Ok(self.empty_range());
        }
        Ok(trimmed)
    }

    fn empty_range(&self) -> PatienceRange {
        PatienceRange {
            start1: 0,
            count1: 0,
            start2: 0,
            count2: 0,
        }
    }

    fn run(&mut self, range: PatienceRange, counter: i64) -> Result<(), ComparisonError> {
        if range.count1 == 0 || range.count2 == 0 {
            self.add_change(range);
            return Ok(());
        }
        let range = self.trim_range(range)?;
        if range.count1 == 0 || range.count2 == 0 {
            return Ok(());
        }
        self.run_trimmed(range, counter)
    }

    fn run_trimmed(&mut self, range: PatienceRange, counter: i64) -> Result<(), ComparisonError> {
        if counter == 0 {
            self.check_reduction(range)?;
        }
        let counter = (counter - 1).max(-1);
        let matching = unique_lcs(UniqueInput {
            first: self.first,
            second: self.second,
            start1: range.start1,
            count1: range.count1,
            start2: range.start2,
            count2: range.count2,
        });
        let Some(matching) = matching else {
            return self.run_myers(range, counter);
        };
        self.run_matching(range, &matching, counter)
    }

    fn run_myers(&mut self, range: PatienceRange, counter: i64) -> Result<(), ComparisonError> {
        if counter >= 0 {
            self.check_reduction(range)?;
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
        range: PatienceRange,
        matching: &UniqueMatching,
        counter: i64,
    ) -> Result<(), ComparisonError> {
        let first1 = matching
            .first_indices
            .first()
            .copied()
            .ok_or(ComparisonError::DiffTooBig)?;
        let first2 = matching
            .second_indices
            .first()
            .copied()
            .ok_or(ComparisonError::DiffTooBig)?;
        self.run(
            PatienceRange {
                start1: range.start1,
                count1: first1,
                start2: range.start2,
                count2: first2,
            },
            counter,
        )?;
        for (previous, current) in matching
            .first_indices
            .windows(2)
            .zip(matching.second_indices.windows(2))
        {
            let Some(gap) = gap_pair(previous, current, range) else {
                continue;
            };
            self.run_gap(gap, counter)?;
        }
        self.run_tail(range, matching, counter)
    }

    fn run_tail(
        &mut self,
        range: PatienceRange,
        matching: &UniqueMatching,
        counter: i64,
    ) -> Result<(), ComparisonError> {
        let last1 = matching
            .first_indices
            .last()
            .copied()
            .ok_or(ComparisonError::DiffTooBig)?;
        let last2 = matching
            .second_indices
            .last()
            .copied()
            .ok_or(ComparisonError::DiffTooBig)?;
        let (tail_start1, tail_count1) =
            tail_start_count(range.count1, last1).ok_or(ComparisonError::DiffTooBig)?;
        let (tail_start2, tail_count2) =
            tail_start_count(range.count2, last2).ok_or(ComparisonError::DiffTooBig)?;
        self.run(
            PatienceRange {
                start1: range.start1 + tail_start1,
                count1: tail_count1,
                start2: range.start2 + tail_start2,
                count2: tail_count2,
            },
            counter,
        )
    }

    fn run_gap(&mut self, input: GapInput, counter: i64) -> Result<(), ComparisonError> {
        let next_start1 = input.previous1 + 1;
        let next_start2 = input.previous2 + 1;
        let gap1 = input
            .range
            .count1
            .min(input.current1)
            .checked_sub(next_start1)
            .ok_or(ComparisonError::DiffTooBig)?;
        let gap2 = input
            .range
            .count2
            .min(input.current2)
            .checked_sub(next_start2)
            .ok_or(ComparisonError::DiffTooBig)?;
        if gap1 > 0 || gap2 > 0 {
            self.run(
                PatienceRange {
                    start1: input.range.start1 + next_start1,
                    count1: gap1,
                    start2: input.range.start2 + next_start2,
                    count2: gap2,
                },
                counter,
            )?;
        }
        Ok(())
    }
}

fn gap_pair(previous: &[usize], current: &[usize], range: PatienceRange) -> Option<GapInput> {
    Some(GapInput {
        range,
        previous1: *previous.first()?,
        current1: *previous.get(1)?,
        previous2: *current.first()?,
        current2: *current.get(1)?,
    })
}

struct GapInput {
    range: PatienceRange,
    previous1: usize,
    current1: usize,
    previous2: usize,
    current2: usize,
}
