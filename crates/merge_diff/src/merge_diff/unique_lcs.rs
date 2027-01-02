use std::collections::HashMap;

pub(crate) struct UniqueMatching {
    pub(crate) first_indices: Vec<usize>,
    pub(crate) second_indices: Vec<usize>,
}

pub(crate) struct UniqueInput<'a> {
    pub(crate) first: &'a [u32],
    pub(crate) second: &'a [u32],
    pub(crate) start1: usize,
    pub(crate) count1: usize,
    pub(crate) start2: usize,
    pub(crate) count2: usize,
}

struct MatchState<'a> {
    matches: &'a mut [usize],
    occurrences: &'a mut HashMap<u32, i64>,
    count: usize,
}

impl MatchState<'_> {
    fn apply(&mut self, value: u32, index: usize) -> bool {
        let current = self.occurrences.get(&value).copied().unwrap_or(0);
        if current == 0 || current == -1 {
            return true;
        }
        let Ok(first_position) = usize::try_from(current - 1) else {
            return false;
        };
        let Some(slot) = self.matches.get_mut(first_position) else {
            return false;
        };
        if *slot == 0 {
            *slot = index + 1;
            self.count += 1;
        } else {
            *slot = 0;
            self.occurrences.insert(value, -1);
            let Some(count) = self.count.checked_sub(1) else {
                return false;
            };
            self.count = count;
        }
        true
    }
}

fn mark_occurrences<'a>(
    occurrences: &'a mut HashMap<u32, i64>,
    first: &[u32],
) -> &'a mut HashMap<u32, i64> {
    for (index, &value) in first.iter().enumerate() {
        let current = occurrences.get(&value).copied().unwrap_or(0);
        if current == -1 {
            continue;
        }
        if current == 0 {
            occurrences.insert(value, index as i64 + 1);
        } else {
            occurrences.insert(value, -1);
        }
    }
    occurrences
}

fn build_matches(input: UniqueInput<'_>) -> Option<Vec<usize>> {
    let first_end = input.start1.checked_add(input.count1)?;
    let second_end = input.start2.checked_add(input.count2)?;
    let first = input.first.get(input.start1..first_end)?;
    let second = input.second.get(input.start2..second_end)?;
    let mut occurrences: HashMap<u32, i64> = HashMap::new();
    let mut matches = vec![0usize; input.count1];
    let occurrences = mark_occurrences(&mut occurrences, first);
    let mut state = MatchState {
        matches: &mut matches,
        occurrences,
        count: 0,
    };
    for (index, &value) in second.iter().enumerate() {
        if !state.apply(value, index) {
            return None;
        }
    }
    Some(matches)
}

fn insertion_position(sequence: &[usize], value: usize) -> Option<usize> {
    let mut low: isize = 0;
    let mut high = isize::try_from(sequence.len()).ok()? - 1;
    while low <= high {
        let middle = (low + high) / 2;
        let middle_value = *sequence.get(usize::try_from(middle).ok()?)?;
        if middle_value < value {
            low = middle + 1;
        } else {
            high = middle - 1;
        }
    }
    usize::try_from(low).ok()
}

struct LisTables<'a> {
    matches: &'a [usize],
    last_element: &'a [usize],
    predecessor: &'a [isize],
    length: usize,
}

struct ReconstructState<'a> {
    tables: &'a LisTables<'a>,
    first_indices: &'a mut [usize],
    second_indices: &'a mut [usize],
}

impl ReconstructState<'_> {
    fn step(&mut self, slot: isize, current: isize) -> Option<isize> {
        let current_index = usize::try_from(current).ok()?;
        let slot_index = usize::try_from(slot).ok()?;
        *self.first_indices.get_mut(slot_index)? = current_index;
        let matched = *self.tables.matches.get(current_index)?;
        *self.second_indices.get_mut(slot_index)? = matched.checked_sub(1)?;
        self.tables.predecessor.get(current_index).copied()
    }
}

fn reconstruct(tables: LisTables<'_>) -> Option<UniqueMatching> {
    let mut first_indices = vec![0usize; tables.length];
    let mut second_indices = vec![0usize; tables.length];
    let mut slot = isize::try_from(tables.length).ok()? - 1;
    let last = tables.last_element.get(tables.length.checked_sub(1)?)?;
    let mut current = isize::try_from(*last).ok()?;
    let mut state = ReconstructState {
        tables: &tables,
        first_indices: &mut first_indices,
        second_indices: &mut second_indices,
    };
    while current != -1 {
        current = state.step(slot, current)?;
        slot -= 1;
    }
    Some(UniqueMatching {
        first_indices,
        second_indices,
    })
}

struct LisBuilder<'a> {
    matches: &'a [usize],
    sequence: Vec<usize>,
    last_element: Vec<usize>,
    predecessor: Vec<isize>,
    length: usize,
}

impl LisBuilder<'_> {
    fn apply(&mut self, index: usize, value: usize) -> Option<()> {
        let active = self.sequence.get(..self.length)?;
        let position = insertion_position(active, value)?;
        if self.skip(position, value)? {
            return Some(());
        }
        self.store(index, position, value)
    }

    fn skip(&self, position: usize, value: usize) -> Option<bool> {
        let current = self.sequence.get(position).copied()?;
        Some(position != self.length && value >= current)
    }

    fn store(&mut self, index: usize, position: usize, value: usize) -> Option<()> {
        *self.sequence.get_mut(position)? = value;
        *self.last_element.get_mut(position)? = index;
        *self.predecessor.get_mut(index)? = self.predecessor_at(position)?;
        if position == self.length {
            self.length += 1;
        }
        Some(())
    }

    fn predecessor_at(&self, position: usize) -> Option<isize> {
        if position == 0 {
            return Some(-1);
        }
        let previous = self.last_element.get(position.checked_sub(1)?)?;
        isize::try_from(*previous).ok()
    }

    fn finish(self) -> Option<UniqueMatching> {
        reconstruct(LisTables {
            matches: self.matches,
            last_element: &self.last_element,
            predecessor: &self.predecessor,
            length: self.length,
        })
    }
}

fn longest_increasing(matches: &[usize]) -> Option<UniqueMatching> {
    let count = matches.iter().filter(|&&value| value != 0).count();
    if count == 0 {
        return None;
    }
    let mut builder = LisBuilder {
        matches,
        sequence: vec![0usize; count],
        last_element: vec![0usize; count],
        predecessor: vec![0isize; matches.len()],
        length: 0,
    };
    for (index, &value) in matches.iter().enumerate() {
        if value != 0 {
            builder.apply(index, value)?;
        }
    }
    builder.finish()
}

pub(crate) fn unique_lcs(input: UniqueInput<'_>) -> Option<UniqueMatching> {
    let matches = build_matches(input)?;
    longest_increasing(&matches)
}
