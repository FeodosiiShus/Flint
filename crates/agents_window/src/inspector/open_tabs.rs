//! The files opened in tabs, and which of them is shown.

use super::*;

/// What the panel shows: the changes, or one open file. While a file that is
/// not there yet loads, what showed before it stays on screen until the file
/// is there or the loading placeholder takes its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    Changes,
    File(PathBuf),
    Loading { file: PathBuf, before: Box<Shown> },
}

impl Shown {
    /// The file this is showing: while one loads, the file that is loading.
    fn file(&self) -> Option<&Path> {
        match self {
            Shown::Changes => None,
            Shown::File(path) | Shown::Loading { file: path, .. } => Some(path.as_path()),
        }
    }

    /// The same showing, with no file left loading.
    fn settled(self) -> Shown {
        match self {
            Shown::Loading { file, .. } => Shown::File(file),
            shown => shown,
        }
    }

    fn rename(&mut self, old: &Path, new_path: &Path) {
        match self {
            Shown::Changes => {}
            Shown::File(path) | Shown::Loading { file: path, .. } => {
                if path.as_path() == old {
                    *path = new_path.to_path_buf();
                }
            }
        }
        if let Shown::Loading { before, .. } = self {
            before.rename(old, new_path);
        }
    }
}

/// The open file tabs and what of them is shown.
pub(super) struct OpenTabs {
    pub(super) tabs: Vec<FileTab>,
    shown: Shown,
    changes_tab_closed: bool,
    pub(super) loading: LoadingGate,
    pub(super) scroll: ScrollHandle,
}

impl OpenTabs {
    pub(super) fn new() -> Self {
        Self {
            tabs: Vec::new(),
            shown: Shown::Changes,
            changes_tab_closed: false,
            loading: LoadingGate::new(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The file tab shown; none shows the changes.
    pub(super) fn file(&self) -> Option<&Path> {
        self.shown.file()
    }

    pub(super) fn is_showing_file(&self, path: &Path) -> bool {
        self.file() == Some(path)
    }

    pub(super) fn shows_changes(&self) -> bool {
        self.shown == Shown::Changes
    }

    pub(super) fn shows_changes_tab(&self) -> bool {
        !self.changes_tab_closed
    }

    pub(super) fn is_changes_tab_closed(&self) -> bool {
        self.changes_tab_closed
    }

    /// The file to draw: while one loads, what showed before it, until the
    /// loading placeholder is up.
    pub(super) fn drawn_file(&self) -> Option<&Path> {
        match &self.shown {
            Shown::Loading { before, .. } if !self.loading.placeholder_visible() => before.file(),
            _ => self.file(),
        }
    }

    /// Shows `path`, which is open already: no file is left loading.
    pub(super) fn show_open_file(&mut self, path: PathBuf) {
        self.shown = Shown::File(path);
    }

    /// Shows `path`, which has to load first. What showed before it stays
    /// behind it, unless a file is loading already: then what showed before
    /// that one stays.
    pub(super) fn show_loading_file(&mut self, path: PathBuf) {
        self.shown = match std::mem::replace(&mut self.shown, Shown::Changes) {
            Shown::Loading { before, .. } => Shown::Loading { file: path, before },
            before => Shown::Loading {
                file: path,
                before: Box::new(before),
            },
        };
    }

    pub(super) fn show_changes(&mut self) {
        self.changes_tab_closed = false;
        self.shown = Shown::Changes;
    }

    /// No file is left loading for what is shown.
    pub(super) fn settle(&mut self) {
        self.shown = std::mem::replace(&mut self.shown, Shown::Changes).settled();
    }

    /// `path` is there: it takes the place of what showed before it.
    pub(super) fn finish_loading(&mut self, path: &Path) {
        if self.is_showing_file(path) {
            self.settle();
        }
    }

    pub(super) fn hide_changes_tab(&mut self) {
        self.changes_tab_closed = true;
    }

    pub(super) fn reopen_changes_tab(&mut self) {
        self.changes_tab_closed = false;
    }

    /// Closes the changes tab. The first file takes its place if the changes
    /// were shown. Returns that file, if there is one.
    pub(super) fn close_changes_tab(&mut self) -> Option<PathBuf> {
        let first = self.tabs.first().map(|tab| tab.path.clone())?;
        self.hide_changes_tab();
        self.settle();
        if self.shown == Shown::Changes {
            self.shown = Shown::File(first.clone());
        }
        Some(first)
    }

    /// After the tab at `index` was removed: if `closed` was shown, the tab
    /// that slides into its place is shown, as browsers do.
    pub(super) fn show_after_closing(&mut self, index: usize, closed: &Path) {
        // Closing any tab ends what showed before a loading file: the file
        // that is loading is drawn from now on.
        self.settle();
        if !self.is_showing_file(closed) {
            return;
        }
        self.shown = match self.file_after_closing(index) {
            Some(path) => Shown::File(path),
            None => Shown::Changes,
        };
    }

    fn file_after_closing(&self, index: usize) -> Option<PathBuf> {
        self.tabs
            .get(index)
            .or_else(|| index.checked_sub(1).and_then(|i| self.tabs.get(i)))
            .map(|tab| tab.path.clone())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// A shown file was renamed, both the one shown and the one before it.
    pub(super) fn rename_shown(&mut self, old: &Path, new_path: &Path) {
        self.shown.rename(old, new_path);
    }
}

impl Default for OpenTabs {
    fn default() -> Self {
        Self::new()
    }
}
