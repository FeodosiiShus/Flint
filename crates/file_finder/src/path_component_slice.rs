use std::{
    borrow::Cow,
    ops::Range,
    path::{Component, Path},
};

#[cfg(test)]
mod path_component_slice_tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PathComponentSlice<'a> {
    path: Cow<'a, Path>,
    path_str: Cow<'a, str>,
    component_ranges: Vec<(Component<'a>, Range<usize>)>,
}

impl<'a> PathComponentSlice<'a> {
    pub(crate) fn new(path: &'a str) -> Self {
        let trimmed_path = Path::new(path).components().as_path().as_os_str();
        let mut component_ranges = Vec::new();
        let mut components = Path::new(trimmed_path).components();
        let len = trimmed_path.as_encoded_bytes().len();
        let mut pos = 0;
        while let Some(component) = components.next() {
            component_ranges.push((component, pos..0));
            pos = len - components.as_path().as_os_str().as_encoded_bytes().len();
        }
        for ((_, range), ancestor) in component_ranges
            .iter_mut()
            .rev()
            .zip(Path::new(trimmed_path).ancestors())
        {
            range.end = ancestor.as_os_str().as_encoded_bytes().len();
        }
        Self {
            path: Cow::Borrowed(Path::new(path)),
            path_str: Cow::Borrowed(path),
            component_ranges,
        }
    }

    pub(crate) fn elision_range(&self, budget: usize, matches: &[usize]) -> Option<Range<usize>> {
        let eligible_range = self.eligible_component_range(matches)?;
        assert!(eligible_range.start <= eligible_range.end);
        if eligible_range.is_empty() {
            return None;
        }
        let elided_range = self.elided_component_range(budget, &eligible_range)?;
        self.component_byte_range(elided_range)
    }

    fn eligible_component_range(&self, matches: &[usize]) -> Option<Range<usize>> {
        assert!(matches.is_sorted());
        let mut matches = matches.iter().copied().peekable();
        let mut longest: Option<Range<usize>> = None;
        let mut cur = 0..0;
        let mut seen_normal = false;
        for (i, (component, range)) in self.component_ranges.iter().enumerate() {
            let is_normal = matches!(component, Component::Normal(_));
            let is_first_normal = is_normal && !seen_normal;
            seen_normal |= is_normal;
            let contains_match = matches.peek().is_some_and(|mat| range.contains(mat));
            if contains_match {
                matches.next();
            }
            let segment = SegmentComponent {
                is_normal,
                is_first_normal,
                is_last: i + 1 == self.component_ranges.len(),
                contains_match,
            };
            if segment.starts_segment() {
                select_longest(&mut longest, cur);
                cur = i + 1..i + 1;
            } else {
                cur.end = i + 1;
            }
        }
        select_longest(&mut longest, cur);
        longest
    }

    fn elided_component_range(
        &self,
        budget: usize,
        eligible_range: &Range<usize>,
    ) -> Option<Range<usize>> {
        let byte_range = self.component_byte_range(eligible_range.clone())?;
        let midpoint = self.path_str.len() / 2;
        let pick_from_end = byte_range.start.abs_diff(midpoint) > byte_range.end.abs_diff(midpoint);
        let mut len_with_elision = self.path_str.len();
        let component_count = eligible_range.end.saturating_sub(eligible_range.start);
        for removed in 1..=component_count {
            let x = if pick_from_end {
                eligible_range.end - removed
            } else {
                eligible_range.start + removed - 1
            };
            len_with_elision -= self.component_encoded_len(x)? + 1;
            if len_with_elision <= budget {
                let elided = if pick_from_end {
                    x..eligible_range.end
                } else {
                    eligible_range.start..x + 1
                };
                return Some(elided);
            }
        }
        None
    }

    fn component_byte_range(&self, component_indices: Range<usize>) -> Option<Range<usize>> {
        if component_indices.start >= component_indices.end {
            return None;
        }
        let start = self.component_ranges.get(component_indices.start)?.1.start;
        let end = self
            .component_ranges
            .get(component_indices.end.checked_sub(1)?)?
            .1
            .end;
        Some(start..end)
    }

    fn component_encoded_len(&self, index: usize) -> Option<usize> {
        let (component, _) = self.component_ranges.get(index)?;
        Some(component.as_os_str().as_encoded_bytes().len())
    }
}

struct SegmentComponent {
    is_normal: bool,
    is_first_normal: bool,
    is_last: bool,
    contains_match: bool,
}

impl SegmentComponent {
    fn starts_segment(&self) -> bool {
        !self.is_normal || self.is_first_normal || self.is_last || self.contains_match
    }
}

fn select_longest(longest: &mut Option<Range<usize>>, candidate: Range<usize>) {
    if longest.as_ref().is_none_or(|old| {
        old.end.saturating_sub(old.start) <= candidate.end.saturating_sub(candidate.start)
    }) {
        *longest = Some(candidate);
    }
}
