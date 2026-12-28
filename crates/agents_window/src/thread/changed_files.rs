use gpui::{Context, SharedString};

use super::{AgentThread, ComputedDiff};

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

impl AgentThread {
    pub(crate) fn set_folder_changes(&mut self, changes: FolderChangeSet, cx: &mut Context<Self>) {
        if self.folder_changes.is_same_as(&changes) {
            return;
        }
        self.folder_changes = changes;
        self.changes_revision += 1;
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

    pub(crate) fn changed_diffs(&self) -> &[ComputedDiff] {
        &self.folder_changes.diffs
    }

    pub(crate) fn changed_file_versions(&self) -> &[usize] {
        &self.folder_changes.versions
    }

    pub(crate) fn changed_file_count(&self) -> usize {
        self.folder_changes.diffs.len()
    }

    pub(crate) fn changes_state(&self) -> &ChangesState {
        &self.folder_changes.state
    }

    pub(crate) fn changes_revision(&self) -> u64 {
        self.changes_revision
    }
}
