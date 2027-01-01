use std::collections::BTreeSet;

use collections::HashSet;
use gpui::Task;

use super::*;

pub(crate) struct DeletedFiles {
    files: HashSet<PathBuf>,
    unchecked: HashSet<PathBuf>,
    checked: HashSet<PathBuf>,
    check_task: Task<()>,
}

impl DeletedFiles {
    pub(in crate::inspector) fn new() -> Self {
        Self {
            files: HashSet::default(),
            unchecked: HashSet::default(),
            checked: HashSet::default(),
            check_task: Task::ready(()),
        }
    }

    pub(in crate::inspector) fn contains(&self, path: &Path) -> bool {
        self.files.contains(path)
    }

    pub(in crate::inspector) fn is_unchecked(&self, path: &Path) -> bool {
        self.unchecked.contains(path)
    }

    pub(in crate::inspector) fn snapshot(&self) -> HashSet<PathBuf> {
        self.files.clone()
    }

    pub(in crate::inspector) fn any_unchecked_under(&self, path: &Path) -> bool {
        self.unchecked.contains(path) || self.files.iter().any(|deleted| deleted.starts_with(path))
    }

    pub(in crate::inspector) fn still_present(&self, fs: &dyn fs::Fs, path: &Path) -> bool {
        fs.path_exists(path) || self.any_unchecked_under(path)
    }

    pub(in crate::inspector) fn reset(&mut self) {
        self.files.clear();
        self.unchecked.clear();
        self.checked.clear();
        self.check_task = Task::ready(());
    }

    /// Clears the check after the last unchecked file was looked at; returns whether the
    /// tree must be redrawn (`had_deleted` is for the changes view).
    pub(in crate::inspector) fn clear_after_empty_check(&mut self) -> (bool, bool) {
        let had_deleted = !self.files.is_empty();
        let tree_changed = had_deleted || !self.unchecked.is_empty();
        self.files.clear();
        self.unchecked.clear();
        self.checked.clear();
        self.check_task = Task::ready(());
        (had_deleted, tree_changed)
    }

    pub(in crate::inspector) fn set_unchecked(&mut self, unchecked: HashSet<PathBuf>) -> bool {
        let changed = self.unchecked != unchecked;
        self.unchecked = unchecked;
        changed
    }

    pub(in crate::inspector) fn unchecked_excluding_checked(
        &self,
        paths: &[PathBuf],
    ) -> HashSet<PathBuf> {
        paths
            .iter()
            .filter(|path| !self.checked.contains(*path))
            .cloned()
            .collect()
    }

    pub(in crate::inspector) fn store_check_task(&mut self, task: Task<()>) {
        self.check_task = task;
    }

    /// Applies a finished check; returns whether anything visible changed.
    pub(in crate::inspector) fn apply_check_result(
        &mut self,
        deleted: HashSet<PathBuf>,
        checked: HashSet<PathBuf>,
    ) -> bool {
        self.checked = checked;
        if self.files != deleted || !self.unchecked.is_empty() {
            self.files = deleted;
            self.unchecked.clear();
            true
        } else {
            false
        }
    }

    pub(in crate::inspector) fn children_in(
        &self,
        directory: &Path,
    ) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut files = BTreeSet::new();
        let mut dirs = BTreeSet::new();
        for path in &self.files {
            let Ok(relative) = path.strip_prefix(directory) else {
                continue;
            };
            let mut components = relative.components();
            let Some(first) = components.next() else {
                continue;
            };
            if components.next().is_none() {
                files.insert(directory.join(first.as_os_str()));
            } else {
                dirs.insert(directory.join(first.as_os_str()));
            }
        }
        (files.into_iter().collect(), dirs.into_iter().collect())
    }
}
