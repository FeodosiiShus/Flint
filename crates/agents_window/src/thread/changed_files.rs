use gpui::{Context, SharedString};

use super::{AgentThread, ComputedDiff};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ChangesRange {
    #[default]
    Uncommitted,
    Branch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum ChangesState {
    #[default]
    Reading,
    NoRepository,
    Read,
    Failed(SharedString),
}

#[derive(Default)]
pub(crate) struct FolderChangeSet {
    pub(crate) diffs: Vec<ComputedDiff>,
    pub(crate) versions: Vec<usize>,
    pub(crate) state: ChangesState,
}

#[derive(Default)]
pub(crate) struct BranchChangeSet {
    pub(crate) diffs: Vec<ComputedDiff>,
    pub(crate) versions: Vec<usize>,
    pub(crate) commits: usize,
    pub(crate) branch: Option<SharedString>,
}

#[derive(Default)]
pub(crate) struct FileChanges {
    pub(crate) folder: FolderChangeSet,
    pub(crate) branch: BranchChangeSet,
    pub(crate) range: ChangesRange,
    /// State and uncommitted count of the folder the session works in now,
    /// alone: the aggregate above spans every followed repository.
    pub(crate) working: (ChangesState, usize),
    pub(crate) revision: u64,
}

impl FolderChangeSet {
    fn is_same_as(&self, other: &Self) -> bool {
        self.state == other.state
            && self.versions == other.versions
            && self.diffs.len() == other.diffs.len()
            && self
                .diffs
                .iter()
                .zip(&other.diffs)
                .all(|(diff, other)| !diff.changes_with(other))
    }
}

impl BranchChangeSet {
    fn is_same_as(&self, other: &Self) -> bool {
        self.commits == other.commits
            && self.branch == other.branch
            && self.versions == other.versions
            && self.diffs.len() == other.diffs.len()
            && self
                .diffs
                .iter()
                .zip(&other.diffs)
                .all(|(diff, other)| !diff.changes_with(other))
    }
}

impl AgentThread {
    pub(crate) fn set_folder_changes(&mut self, changes: FolderChangeSet, cx: &mut Context<Self>) {
        if self.changes.folder.is_same_as(&changes) {
            return;
        }
        self.changes.folder = changes;
        self.changes.revision += 1;
        cx.notify();
    }

    pub(crate) fn set_working_changes(
        &mut self,
        working: (ChangesState, usize),
        cx: &mut Context<Self>,
    ) {
        if self.changes.working == working {
            return;
        }
        self.changes.working = working;
        self.changes.revision += 1;
        cx.notify();
    }

    pub(crate) fn set_branch_changes(&mut self, changes: BranchChangeSet, cx: &mut Context<Self>) {
        if self.changes.branch.is_same_as(&changes) {
            return;
        }
        self.changes.branch = changes;
        self.changes.revision += 1;
        cx.notify();
    }

    pub(crate) fn set_changes_range(&mut self, range: ChangesRange, cx: &mut Context<Self>) {
        if self.changes.range == range {
            return;
        }
        self.changes.range = range;
        self.changes.revision += 1;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_changed_texts(
        &mut self,
        files: &[(&str, Option<&str>, &str)],
        cx: &mut Context<Self>,
    ) {
        let diffs = files
            .iter()
            .map(|(path, old_text, new_text)| {
                ComputedDiff::new(super::FileDiff {
                    path: path.into(),
                    old_text: old_text.map(ToOwned::to_owned),
                    new_text: (*new_text).to_string(),
                })
            })
            .collect::<Vec<_>>();
        let changes = FolderChangeSet {
            versions: vec![1; diffs.len()],
            diffs,
            state: ChangesState::Read,
        };
        self.set_folder_changes(changes, cx);
    }

    fn selected_changes(&self) -> (&[ComputedDiff], &[usize]) {
        match self.changes.range {
            ChangesRange::Uncommitted => {
                (&self.changes.folder.diffs, &self.changes.folder.versions)
            }
            ChangesRange::Branch if self.changes.branch.commits > 0 => {
                (&self.changes.branch.diffs, &self.changes.branch.versions)
            }
            ChangesRange::Branch => (&self.changes.folder.diffs, &self.changes.folder.versions),
        }
    }

    pub(crate) fn changed_diffs(&self) -> &[ComputedDiff] {
        self.selected_changes().0
    }

    pub(crate) fn changed_file_versions(&self) -> &[usize] {
        self.selected_changes().1
    }

    pub(crate) fn changed_file_count(&self) -> usize {
        self.changed_diffs().len()
    }

    pub(crate) fn changes_state(&self) -> &ChangesState {
        &self.changes.folder.state
    }

    pub(crate) fn changes_range(&self) -> ChangesRange {
        self.changes.range
    }

    /// State and uncommitted count of the folder the session works in now.
    pub(crate) fn working_changes(&self) -> (ChangesState, usize) {
        self.changes.working.clone()
    }

    #[cfg(test)]
    pub(crate) fn uncommitted_file_count(&self) -> usize {
        self.changes.folder.diffs.len()
    }

    pub(crate) fn branch_commit_count(&self) -> usize {
        self.changes.branch.commits
    }

    pub(crate) fn branch_name(&self) -> Option<&SharedString> {
        self.changes.branch.branch.as_ref()
    }

    pub(crate) fn changes_revision(&self) -> u64 {
        self.changes.revision
    }
}
