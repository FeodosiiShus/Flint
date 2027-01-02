use super::*;
use std::cell::OnceCell;

#[derive(Default, Debug, Clone)]
pub(super) struct Marks {
    entries: Vec<SelectedEntry>,
    counts: HashMap<SelectedEntry, usize>,
    snapshot: OnceCell<Arc<[SelectedEntry]>>,
}

impl Marks {
    pub(super) fn contains(&self, entry: &SelectedEntry) -> bool {
        self.counts.contains_key(entry)
    }

    pub(super) fn snapshot(&self) -> Arc<[SelectedEntry]> {
        self.snapshot
            .get_or_init(|| Arc::from(self.entries.clone()))
            .clone()
    }

    fn invalidate_snapshot(&mut self) {
        self.snapshot = OnceCell::new();
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.counts.clear();
        self.invalidate_snapshot();
    }

    pub(super) fn push(&mut self, entry: SelectedEntry) {
        self.entries.push(entry);
        *self.counts.entry(entry).or_insert(0) += 1;
        self.invalidate_snapshot();
    }

    pub(super) fn insert_unique(&mut self, entry: SelectedEntry) {
        self.insert_unique_iter([entry]);
    }

    pub(super) fn insert_unique_iter(&mut self, iter: impl IntoIterator<Item = SelectedEntry>) {
        let mut changed = false;
        for entry in iter {
            if let std::collections::hash_map::Entry::Vacant(count) = self.counts.entry(entry) {
                count.insert(1);
                self.entries.push(entry);
                changed = true;
            }
        }
        if changed {
            self.invalidate_snapshot();
        }
    }

    pub(super) fn toggle(&mut self, entry: SelectedEntry) {
        if let Some(index) = self.entries.iter().position(|marked| *marked == entry) {
            self.entries.remove(index);
            let remaining = self.counts.get_mut(&entry).map(|count| {
                *count -= 1;
                *count
            });
            if remaining == Some(0) {
                self.counts.remove(&entry);
            }
        } else {
            self.counts.insert(entry, 1);
            self.entries.push(entry);
        }
        self.invalidate_snapshot();
    }

    pub(super) fn retain(&mut self, keep: impl FnMut(&SelectedEntry) -> bool) {
        let len = self.entries.len();
        self.entries.retain(keep);
        if self.entries.len() != len {
            self.counts.clear();
            for entry in &self.entries {
                *self.counts.entry(*entry).or_insert(0) += 1;
            }
            self.invalidate_snapshot();
        }
    }
}

impl Deref for Marks {
    type Target = [SelectedEntry];
    fn deref(&self) -> &Self::Target {
        &self.entries
    }
}

impl From<Vec<SelectedEntry>> for Marks {
    fn from(entries: Vec<SelectedEntry>) -> Self {
        let mut counts: HashMap<SelectedEntry, usize> =
            HashMap::with_capacity_and_hasher(entries.len(), Default::default());
        for entry in &entries {
            *counts.entry(*entry).or_insert(0) += 1;
        }
        Self {
            entries,
            counts,
            snapshot: OnceCell::new(),
        }
    }
}

impl From<Marks> for Arc<[SelectedEntry]> {
    fn from(marks: Marks) -> Self {
        Arc::from(marks.entries)
    }
}

#[cfg(test)]
std::thread_local! {
    static DETAILS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn record_details_built(count: usize) {
    DETAILS_BUILT.with(|built| built.set(built.get() + count));
}

impl State {
    pub(super) fn selections_in_range(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = SelectedEntry> + '_ {
        let mut offset = 0;
        self.visible_entries.iter().flat_map(move |visible| {
            let base = offset;
            let len = visible.entries.len();
            offset += len;
            let start = range.start.saturating_sub(base).min(len);
            let end = range.end.saturating_sub(base).min(len);
            let worktree_id = visible.worktree_id;
            let entries = visible.entries.get(start..end).unwrap_or(&[]);
            entries.iter().map(move |entry| SelectedEntry {
                worktree_id,
                entry_id: entry.id,
            })
        })
    }
}

impl ProjectPanel {
    pub(super) fn marks_snapshot(&self) -> Arc<[SelectedEntry]> {
        self.marked_entries.snapshot()
    }

    pub(super) fn clear_marks(&mut self) {
        self.marked_entries.clear();
    }

    pub(super) fn push_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.push(entry);
    }

    pub(super) fn insert_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.insert_unique(entry);
    }

    pub(super) fn toggle_mark(&mut self, entry: SelectedEntry) {
        self.marked_entries.toggle(entry);
    }

    pub(super) fn has_mark(&self, entry: &SelectedEntry) -> bool {
        self.marked_entries.contains(entry)
    }

    pub(super) fn retain_marks(&mut self, keep: impl FnMut(&SelectedEntry) -> bool) {
        self.marked_entries.retain(keep);
    }

    pub(super) fn mark_visible_range(&mut self, range: Range<usize>) {
        let Self {
            state,
            marked_entries,
            ..
        } = self;
        let selections = state.selections_in_range(range);
        marked_entries.insert_unique_iter(selections);
    }

    pub(super) fn file_abs_paths_to_diff(&self, cx: &Context<Self>) -> Option<(PathBuf, PathBuf)> {
        let mut selections_abs_path = self
            .marked_entries
            .iter()
            .filter_map(|entry| {
                let project = self.project.read(cx);
                let worktree = project.worktree_for_id(entry.worktree_id, cx)?;
                let entry = worktree.read(cx).entry_for_id(entry.entry_id)?;
                if !entry.is_file() {
                    return None;
                }
                Some(worktree.read(cx).absolutize(&entry.path))
            })
            .rev();

        let last_path = selections_abs_path.next()?;
        let previous_to_last = selections_abs_path.next()?;
        Some((previous_to_last, last_path))
    }

    pub(super) fn marked_neighbours(
        &self,
        entry_id: ProjectEntryId,
        worktree_id: WorktreeId,
    ) -> (bool, bool) {
        let Some((worktree_ix, entry_ix, _)) = self.index_for_entry(entry_id, worktree_id) else {
            return (false, false);
        };
        let Some(visible) = self.state.visible_entries.get(worktree_ix) else {
            return (false, false);
        };
        let is_marked_at = |ix: Option<usize>| {
            ix.and_then(|ix| visible.entries.get(ix))
                .is_some_and(|entry| {
                    self.has_mark(&SelectedEntry {
                        worktree_id,
                        entry_id: entry.id,
                    })
                })
        };
        (
            is_marked_at(entry_ix.checked_sub(1)),
            is_marked_at(entry_ix.checked_add(1)),
        )
    }

    pub(super) fn effective_entries(&self) -> BTreeSet<SelectedEntry> {
        if let Some(selection) = self.selection {
            let selection = SelectedEntry {
                entry_id: self.resolve_entry(selection.entry_id),
                worktree_id: selection.worktree_id,
            };

            // Default to using just the selected item when nothing is marked.
            if self.marked_entries.is_empty() {
                return BTreeSet::from([selection]);
            }

            // Allow operating on the selected item even when something else is marked,
            // making it easier to perform one-off actions without clearing a mark.
            if self.marked_entries.len() == 1 && !self.has_mark(&selection) {
                return BTreeSet::from([selection]);
            }
        }

        // Return only marked entries since we've already handled special cases where
        // only selection should take precedence. At this point, marked entries may or
        // may not include the current selection, which is intentional.
        self.marked_entries
            .iter()
            .map(|entry| SelectedEntry {
                entry_id: self.resolve_entry(entry.entry_id),
                worktree_id: entry.worktree_id,
            })
            .collect::<BTreeSet<_>>()
    }
}

#[cfg(test)]
mod tests;
