use collections::{BTreeSet, HashSet};

use anyhow::Result;
use fs::Fs;
use gpui::SharedString;
use ui::Color;

use super::*;

pub(crate) const MAX_WALK_ENTRIES: usize = 20_000;
const SKIPPED_DIRECTORIES: &[&str] = &[".git", "node_modules", "target"];
const HIDDEN_ENTRIES: &[&str] = &[".git"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TreeEntry {
    pub(crate) path: PathBuf,
    pub(crate) is_dir: bool,
}

#[derive(PartialEq)]
pub(crate) enum Listing {
    Loading,
    Loaded(Vec<TreeEntry>),
    Failed(SharedString),
}

#[derive(Clone)]
pub(crate) struct Folder(pub(crate) Vec<TreeEntry>);

impl Folder {
    pub(crate) async fn read(fs: &dyn Fs, path: &Path) -> Result<Self> {
        Ok(Self(list_directory(fs, path).await?))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TreeRow {
    Directory {
        path: PathBuf,
        depth: usize,
        expanded: bool,
        changed: bool,
        changed_count: usize,
        display_name: SharedString,
        ignored: bool,
    },
    File {
        path: PathBuf,
        depth: usize,
        status: Option<Color>,
        ignored: bool,
        deleted: bool,
        added: Option<usize>,
        removed: Option<usize>,
    },
    Match {
        path: PathBuf,
        parent: SharedString,
        status: Option<Color>,
        ignored: bool,
        name_highlights: Vec<usize>,
        parent_highlights: Vec<usize>,
        added: Option<usize>,
        removed: Option<usize>,
    },
    NameEdit {
        path: Option<PathBuf>,
        depth: usize,
    },
    Message {
        text: SharedString,
        depth: usize,
    },
    Loading {
        text: &'static str,
        depth: usize,
    },
}

impl TreeRow {
    pub(super) fn path(&self) -> Option<&Path> {
        match self {
            Self::Directory { path, .. } | Self::File { path, .. } | Self::Match { path, .. } => {
                Some(path)
            }
            Self::NameEdit { path, .. } => path.as_deref(),
            Self::Message { .. } | Self::Loading { .. } => None,
        }
    }

    pub(super) fn is_directory(&self) -> bool {
        matches!(self, Self::Directory { .. })
    }

    pub(super) fn depth(&self) -> usize {
        match self {
            Self::Directory { depth, .. }
            | Self::File { depth, .. }
            | Self::NameEdit { depth, .. }
            | Self::Message { depth, .. }
            | Self::Loading { depth, .. } => *depth,
            Self::Match { .. } => 0,
        }
    }

    pub(super) fn is_name_edit(&self) -> bool {
        matches!(self, Self::NameEdit { .. })
    }

    pub(super) fn is_expanded_directory(&self) -> bool {
        matches!(self, Self::Directory { expanded: true, .. })
    }
}

struct CollectContext<'a> {
    auto_fold: bool,
    edit_directory: Option<&'a Path>,
    edit_replaces: Option<&'a Path>,
}

/// Where collecting rows stands: a folder and how deep it is.
struct CollectAt<'a> {
    directory: &'a Path,
    depth: usize,
}

struct ListingRow<'a> {
    empty: bool,
    listing: ListingState,
    depth: usize,
    rows: &'a mut Vec<TreeRow>,
}

struct ListingState {
    failed: Option<SharedString>,
    loading: bool,
}

struct CollectTail<'a> {
    start: usize,
    edit_here: bool,
    edit_placed: bool,
    loading: bool,
    depth: usize,
    context: &'a CollectContext<'a>,
    rows: &'a mut Vec<TreeRow>,
}

struct RowCollect<'a> {
    depth: usize,
    context: &'a CollectContext<'a>,
    rows: &'a mut Vec<TreeRow>,
}

struct ChangedCollect<'a> {
    layout: &'a ChangedLayout<'a>,
    context: &'a CollectContext<'a>,
}

struct ChangedLayout<'a> {
    directories: &'a BTreeSet<PathBuf>,
    files: &'a BTreeSet<PathBuf>,
}

impl Inspector {
    pub(crate) fn tree_rows(&mut self) -> Rc<[TreeRow]> {
        if let Some(rows) = &self.files.tree.tree_rows {
            return rows.clone();
        }
        let mut rows = Vec::new();
        if !self.files.tree.filter_query.trim().is_empty() {
            self.collect_matches(&mut rows);
        } else if self.files.tree.changed_only {
            self.collect_changed_only_rows(&mut rows);
        } else {
            let auto_fold = self.files.tree.auto_fold_dirs;
            let edit_directory = self.name_edit().map(|edit| edit.directory.clone());
            let edit_replaces = self.name_edit().and_then(|edit| edit.replaces.clone());
            let context = CollectContext {
                auto_fold,
                edit_directory: edit_directory.as_deref(),
                edit_replaces: edit_replaces.as_deref(),
            };
            self.collect_tree_rows(
                CollectAt {
                    directory: &self.session.directory,
                    depth: 0,
                },
                &context,
                &mut rows,
            );
        }
        let rows = Rc::<[TreeRow]>::from(rows);
        self.files.tree.tree_rows = Some(rows.clone());
        rows
    }

    fn collect_tree_rows(
        &self,
        at: CollectAt<'_>,
        context: &CollectContext<'_>,
        rows: &mut Vec<TreeRow>,
    ) {
        let CollectAt { directory, depth } = at;
        let start = rows.len();
        let edit_here = context.edit_directory == Some(directory);
        let mut edit_placed = false;
        if edit_here && context.edit_replaces.is_none() {
            rows.push(TreeRow::NameEdit { path: None, depth });
            edit_placed = true;
        }

        let (entries, listing) = self.entries_in(directory);
        let loading = listing.loading;
        if self.empty_listing_row(ListingRow {
            empty: entries.is_empty() && !edit_placed,
            listing,
            depth,
            rows,
        }) {
            return;
        }

        for entry in entries {
            let collect = RowCollect {
                depth,
                context,
                rows: &mut *rows,
            };
            if self.collect_entry(&entry, collect) {
                edit_placed = true;
            }
        }

        self.collect_tail(CollectTail {
            start,
            edit_here,
            edit_placed,
            loading,
            depth,
            context,
            rows,
        });
    }

    fn collect_tail(&self, tail: CollectTail<'_>) {
        let CollectTail {
            start,
            edit_here,
            edit_placed,
            loading,
            depth,
            context,
            rows,
        } = tail;
        if edit_here && context.edit_replaces.is_some() && !edit_placed {
            rows.insert(
                start,
                TreeRow::NameEdit {
                    path: context.edit_replaces.map(Path::to_path_buf),
                    depth,
                },
            );
        }
        if loading {
            rows.push(TreeRow::Loading {
                text: "Loading…",
                depth,
            });
        }
    }

    fn entries_in(&self, directory: &Path) -> (Vec<TreeEntry>, ListingState) {
        let (deleted_files, deleted_dirs) = self.deleted_children_in(directory);
        let mut entries = Vec::new();
        let mut failed = None;
        let mut loading = false;
        match self.files.tree.listings.get(directory) {
            Some(Listing::Loaded(loaded)) => entries.extend(loaded.iter().cloned()),
            Some(Listing::Failed(error)) => failed = Some(error.clone()),
            Some(Listing::Loading) | None => loading = true,
        }
        for path in deleted_files {
            if !entries.iter().any(|entry| entry.path == path) {
                entries.push(TreeEntry {
                    path,
                    is_dir: false,
                });
            }
        }
        for path in deleted_dirs {
            if !entries.iter().any(|entry| entry.path == path) {
                entries.push(TreeEntry { path, is_dir: true });
            }
        }
        sort_entries(&mut entries);
        (entries, ListingState { failed, loading })
    }

    fn empty_listing_row(&self, row: ListingRow<'_>) -> bool {
        let ListingRow {
            empty,
            listing,
            depth,
            rows,
        } = row;
        if !empty {
            return false;
        }
        if let Some(error) = listing.failed {
            rows.push(TreeRow::Message { text: error, depth });
            return true;
        }
        if listing.loading {
            rows.push(TreeRow::Loading {
                text: "Loading…",
                depth,
            });
            return true;
        }
        false
    }

    fn collect_entry(&self, entry: &TreeEntry, collect: RowCollect<'_>) -> bool {
        let RowCollect {
            depth,
            context,
            rows,
        } = collect;
        if context.edit_replaces == Some(entry.path.as_path()) {
            rows.push(TreeRow::NameEdit {
                path: Some(entry.path.clone()),
                depth,
            });
            return true;
        }
        if entry.is_dir {
            self.collect_directory_entry(
                entry,
                RowCollect {
                    depth,
                    context,
                    rows,
                },
            );
        } else if !self.files.tree.unchecked_files.contains(&entry.path) {
            self.collect_file_entry(entry, depth, rows);
        }
        false
    }

    fn collect_directory_entry(&self, entry: &TreeEntry, collect: RowCollect<'_>) {
        let RowCollect {
            depth,
            context,
            rows,
        } = collect;
        let (display_name, chain) =
            self.folded_chain(&entry.path, context.auto_fold, context.edit_directory);
        let path = chain.last().cloned().unwrap_or_else(|| entry.path.clone());
        let expanded = self.files.tree.expanded.contains(&path)
            || context
                .edit_directory
                .is_some_and(|edit| edit.starts_with(&path));
        let ignored = self.is_ignored(&path);
        let changed_count = self.changed_count(&path);
        rows.push(TreeRow::Directory {
            path: path.clone(),
            depth,
            expanded,
            changed: changed_count > 0,
            changed_count,
            display_name,
            ignored,
        });
        if expanded {
            self.collect_tree_rows(
                CollectAt {
                    directory: &path,
                    depth: depth + 1,
                },
                context,
                rows,
            );
        }
    }

    fn collect_file_entry(&self, entry: &TreeEntry, depth: usize, rows: &mut Vec<TreeRow>) {
        let deleted = self.files.tree.deleted_files.contains(&entry.path);
        let status = self.change_status(&entry.path);
        let ignored = self.is_ignored(&entry.path);
        let (added, removed) = self.change_counts(&entry.path);
        rows.push(TreeRow::File {
            path: entry.path.clone(),
            depth,
            status,
            ignored,
            deleted,
            added,
            removed,
        });
    }

    fn folded_chain(
        &self,
        path: &Path,
        auto_fold: bool,
        edit_directory: Option<&Path>,
    ) -> (SharedString, Vec<PathBuf>) {
        let mut chain = vec![path.to_path_buf()];
        let mut display = file_name(path);
        if auto_fold {
            while let Some(next) = self.folded_step(chain.last(), edit_directory) {
                display.push('/');
                display.push_str(&file_name(&next));
                chain.push(next);
            }
        }
        (display.into(), chain)
    }

    fn folded_step(
        &self,
        current: Option<&PathBuf>,
        edit_directory: Option<&Path>,
    ) -> Option<PathBuf> {
        let current = current?;
        if Some(current.as_path()) == edit_directory || self.has_deleted_children(current) {
            return None;
        }
        let only = self.only_child_of(current)?;
        if !only.is_dir || self.is_ignored(&only.path) {
            return None;
        }
        Some(only.path.clone())
    }

    fn has_deleted_children(&self, directory: &Path) -> bool {
        let (deleted_files, deleted_dirs) = self.deleted_children_in(directory);
        !deleted_files.is_empty() || !deleted_dirs.is_empty()
    }

    fn only_child_of(&self, directory: &Path) -> Option<&TreeEntry> {
        let Listing::Loaded(entries) = self.files.tree.listings.get(directory)? else {
            return None;
        };
        let [only] = entries.as_slice() else {
            return None;
        };
        Some(only)
    }

    pub(crate) fn visible_chain_folders(&mut self) -> HashSet<PathBuf> {
        let rows = self.tree_rows();
        let mut folders = HashSet::default();
        for row in rows.iter() {
            let TreeRow::Directory {
                path, display_name, ..
            } = row
            else {
                continue;
            };
            if !display_name.contains('/') {
                continue;
            }
            folders.insert(path.clone());
            for ancestor in path.ancestors().skip(1) {
                if ancestor == self.session.directory
                    || !ancestor.starts_with(&self.session.directory)
                {
                    break;
                }
                if self.files.tree.listings.contains_key(ancestor) {
                    folders.insert(ancestor.to_path_buf());
                }
            }
        }
        folders
    }

    fn deleted_children_in(&self, directory: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut files = BTreeSet::new();
        let mut dirs = BTreeSet::new();
        for path in &self.files.tree.deleted_files {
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

    fn collect_changed_only_rows(&self, rows: &mut Vec<TreeRow>) {
        let edit_directory = self.name_edit().map(|edit| edit.directory.clone());
        let edit_replaces = self.name_edit().and_then(|edit| edit.replaces.clone());
        if self.folder.changes.is_empty() {
            if edit_directory.as_deref() == Some(self.session.directory.as_path())
                && edit_replaces.is_none()
            {
                rows.push(TreeRow::NameEdit {
                    path: None,
                    depth: 0,
                });
                return;
            }
            rows.push(TreeRow::Message {
                text: "No changed files".into(),
                depth: 0,
            });
            return;
        }
        let mut directories = BTreeSet::new();
        let mut files = BTreeSet::new();
        for change in &self.folder.changes {
            let path = &change.diff.path;
            files.insert(path.clone());
            let mut ancestor = path.parent();
            while let Some(directory) = ancestor {
                if directory == self.session.directory
                    || !directory.starts_with(&self.session.directory)
                {
                    break;
                }
                directories.insert(directory.to_path_buf());
                ancestor = directory.parent();
            }
        }
        let context = CollectContext {
            auto_fold: false,
            edit_directory: edit_directory.as_deref(),
            edit_replaces: edit_replaces.as_deref(),
        };
        let layout = ChangedLayout {
            directories: &directories,
            files: &files,
        };
        self.collect_changed_directory(
            CollectAt {
                directory: &self.session.directory,
                depth: 0,
            },
            ChangedCollect {
                layout: &layout,
                context: &context,
            },
            rows,
        );
    }

    fn collect_changed_directory(
        &self,
        at: CollectAt<'_>,
        collect: ChangedCollect<'_>,
        rows: &mut Vec<TreeRow>,
    ) {
        let ChangedCollect { layout, context } = collect;
        let CollectAt { directory, depth } = at;
        let edit_here = context.edit_directory == Some(directory);
        if edit_here && context.edit_replaces.is_none() {
            rows.push(TreeRow::NameEdit { path: None, depth });
        }
        let mut child_dirs = layout
            .directories
            .iter()
            .filter(|path| path.parent() == Some(directory))
            .cloned()
            .collect::<Vec<_>>();
        child_dirs.sort_by_cached_key(|path| file_name(path).to_lowercase());
        for child in child_dirs {
            let changed_count = self.changed_count(&child);
            let ignored = self.is_ignored(&child);
            rows.push(TreeRow::Directory {
                display_name: file_name(&child).into(),
                path: child.clone(),
                depth,
                expanded: true,
                changed: true,
                changed_count,
                ignored,
            });
            self.collect_changed_directory(
                CollectAt {
                    directory: &child,
                    depth: depth + 1,
                },
                ChangedCollect { layout, context },
                rows,
            );
        }
        let mut child_files = layout
            .files
            .iter()
            .filter(|path| path.parent() == Some(directory))
            .cloned()
            .collect::<Vec<_>>();
        child_files.sort_by_cached_key(|path| file_name(path).to_lowercase());
        for path in child_files {
            if context.edit_replaces == Some(path.as_path()) {
                rows.push(TreeRow::NameEdit {
                    path: Some(path),
                    depth,
                });
                continue;
            }
            let deleted = self.files.tree.deleted_files.contains(&path);
            let status = self.change_status(&path);
            let ignored = self.is_ignored(&path);
            let (added, removed) = self.change_counts(&path);
            rows.push(TreeRow::File {
                path,
                depth,
                status,
                ignored,
                deleted,
                added,
                removed,
            });
        }
    }

    pub(crate) fn change_status(&self, path: &Path) -> Option<Color> {
        if self.files.tree.deleted_files.contains(path) {
            return Some(Color::Deleted);
        }
        self.files
            .tree
            .change_stats
            .paths
            .get(path)
            .map(|entry| entry.status)
    }

    pub(crate) fn changed_count(&self, directory: &Path) -> usize {
        self.files
            .tree
            .change_stats
            .folders
            .get(directory)
            .map_or(0, |folder| folder.count)
    }

    pub(crate) fn change_counts(&self, path: &Path) -> (Option<usize>, Option<usize>) {
        self.files
            .tree
            .change_stats
            .paths
            .get(path)
            .map_or((None, None), |entry| (entry.added, entry.removed))
    }

    pub(crate) fn total_line_counts(&self) -> Option<(usize, usize)> {
        total_line_counts(&self.folder.changes)
    }

    pub(crate) fn load_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.files
            .tree
            .listings
            .entry(directory.clone())
            .or_insert(Listing::Loading);
        if self.files.tree.listing_tasks.contains_key(&directory) {
            self.files.tree.outdated_listings.insert(directory);
            return;
        }
        let fs = self.session.fs.clone();
        let listed = cx.background_spawn({
            let directory = directory.clone();
            async move { list_directory(fs.as_ref(), &directory).await }
        });
        let task = cx.spawn({
            let directory = directory.clone();
            async move |this, cx| {
                let listing = match listed.await {
                    Ok(entries) => Listing::Loaded(entries),
                    Err(error) => Listing::Failed(format!("{error:#}").into()),
                };
                this.update(cx, |this, cx| {
                    this.files.tree.listing_tasks.remove(&directory);
                    if this.files.tree.outdated_listings.remove(&directory) {
                        this.load_directory(directory.clone(), cx);
                    }
                    if this.files.tree.listings.get(&directory) == Some(&listing) {
                        return;
                    }
                    let holds_one_folder = matches!(
                        &listing,
                        Listing::Loaded(entries)
                            if matches!(entries.as_slice(), [only] if only.is_dir)
                    );
                    this.files.tree.listings.insert(directory.clone(), listing);
                    this.files.tree.tree_rows = None;
                    this.load_visible_directory_children(&directory, cx);
                    this.finish_pending_reveal(cx);
                    if holds_one_folder {
                        this.sync_disk_watch(cx);
                    }
                    cx.notify();
                })
                .log_err();
            }
        });
        self.files.tree.listing_tasks.insert(directory, task);
    }

    fn load_visible_directory_children(&mut self, directory: &Path, cx: &mut Context<Self>) {
        if !self.files.tree.auto_fold_dirs {
            return;
        }
        let entries = match self.files.tree.listings.get(directory) {
            Some(Listing::Loaded(entries)) => entries.clone(),
            _ => return,
        };
        if self.load_only_directory(entries.as_slice(), cx) {
            return;
        }
        if !self.is_visible_folder(directory) {
            return;
        }
        for entry in entries {
            if entry.is_dir && !self.files.tree.listings.contains_key(&entry.path) {
                self.load_directory(entry.path, cx);
            }
        }
    }

    fn load_only_directory(&mut self, entries: &[TreeEntry], cx: &mut Context<Self>) -> bool {
        let [only] = entries else {
            return false;
        };
        if !only.is_dir {
            return false;
        }
        if !self.files.tree.listings.contains_key(&only.path) {
            self.load_directory(only.path.clone(), cx);
        }
        true
    }

    fn is_visible_folder(&self, directory: &Path) -> bool {
        directory == self.session.directory
            || self.files.tree.expanded.contains(directory)
            || self
                .name_edit()
                .is_some_and(|edit| edit.directory.starts_with(directory))
    }

    pub(crate) fn toggle_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if !self.files.tree.expanded.remove(&directory) {
            let shown = self
                .files
                .tree
                .expanded
                .iter()
                .filter(|expanded| expanded.starts_with(&directory))
                .chain([&directory])
                .cloned()
                .collect::<Vec<_>>();
            for directory in shown {
                self.load_directory(directory, cx);
            }
            self.files.tree.expanded.insert(directory);
        }
        self.sync_disk_watch(cx);
        self.files.tree.tree_rows = None;
        cx.notify();
    }

    pub(crate) fn show_folder(&mut self, folder: Folder, cx: &mut Context<Self>) {
        let directory = self.session.directory.clone();
        self.files
            .tree
            .listings
            .insert(directory.clone(), Listing::Loaded(folder.0));
        self.files.tree.tree_rows = None;
        self.load_visible_directory_children(&directory, cx);
    }

    fn clear_deleted_without_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_deleted = !self.files.tree.deleted_files.is_empty();
        let tree_changed = had_deleted || !self.files.tree.unchecked_files.is_empty();
        self.files.tree.deleted_files.clear();
        self.files.tree.unchecked_files.clear();
        self.files.tree.checked_files.clear();
        self.files.tree.deleted_files_check = Task::ready(());
        if tree_changed {
            self.files.tree.tree_rows = None;
        }
        if had_deleted {
            let changes = self.folder.changes.clone();
            let deleted_files = self.files.tree.deleted_files.clone();
            let changes_view = self.folder.view.clone();
            changes_view.update(cx, |view, cx| {
                view.set_changes(&changes, &deleted_files, window, cx);
            });
        }
    }

    pub(crate) fn check_deleted_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let without_text = self
            .folder
            .changes
            .iter()
            .filter(|change| change.diff.old_text.is_some() && change.diff.new_text.is_empty())
            .map(|change| change.diff.path.clone())
            .collect::<Vec<_>>();
        if without_text.is_empty() {
            self.clear_deleted_without_text(window, cx);
            return;
        }
        let unchecked_files = without_text
            .iter()
            .filter(|path| !self.files.tree.checked_files.contains(*path))
            .cloned()
            .collect();
        if self.files.tree.unchecked_files != unchecked_files {
            self.files.tree.unchecked_files = unchecked_files;
            self.files.tree.tree_rows = None;
        }
        let fs = self.session.fs.clone();
        self.files.tree.deleted_files_check = cx.spawn_in(window, async move |this, cx| {
            let mut deleted_files = HashSet::default();
            for path in &without_text {
                if matches!(fs.metadata(path).await, Ok(None)) {
                    deleted_files.insert(path.clone());
                }
            }
            this.update_in(cx, |this, window, cx| {
                this.files.tree.checked_files = without_text.into_iter().collect();
                if this.files.tree.deleted_files != deleted_files
                    || !this.files.tree.unchecked_files.is_empty()
                {
                    this.files.tree.deleted_files = deleted_files;
                    this.files.tree.unchecked_files.clear();
                    this.files.tree.tree_rows = None;
                    let changes = this.folder.changes.clone();
                    let deleted_files = this.files.tree.deleted_files.clone();
                    let changes_view = this.folder.view.clone();
                    changes_view.update(cx, |view, cx| {
                        view.set_changes(&changes, &deleted_files, window, cx);
                    });
                    cx.notify();
                }
            })
            .log_err();
        });
    }
}

pub(crate) async fn list_directory(fs: &dyn Fs, directory: &Path) -> Result<Vec<TreeEntry>> {
    let mut paths = Vec::new();
    let mut listed = fs.read_dir(directory).await?;
    while let Some(path) = listed.next().await {
        let Some(path) = path.log_err() else {
            continue;
        };
        if path
            .file_name()
            .is_some_and(|name| HIDDEN_ENTRIES.iter().any(|hidden| name == *hidden))
        {
            continue;
        }
        paths.push(path);
    }
    let metadata = read_metadata(fs, &paths).await;
    let mut entries = paths
        .into_iter()
        .zip(metadata)
        .map(|(path, metadata)| TreeEntry {
            path,
            is_dir: metadata.is_some_and(|metadata| metadata.is_dir),
        })
        .collect::<Vec<_>>();
    sort_entries(&mut entries);
    Ok(entries)
}

pub(crate) async fn read_metadata(fs: &dyn Fs, paths: &[PathBuf]) -> Vec<Option<fs::Metadata>> {
    futures::future::join_all(
        paths
            .iter()
            .map(|path| async move { fs.metadata(path).await.log_err().flatten() }),
    )
    .await
}

pub(crate) fn sort_entries(entries: &mut [TreeEntry]) {
    entries.sort_by_cached_key(|entry| {
        let name = entry
            .path
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (!entry.is_dir, name)
    });
}

pub(crate) fn is_skipped_directory(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| SKIPPED_DIRECTORIES.iter().any(|skipped| name == *skipped))
}

pub(crate) fn total_line_counts(changes: &[ChangedFile]) -> Option<(usize, usize)> {
    if changes.is_empty() {
        return Some((0, 0));
    }
    sum_of_counts(changes.iter().map(ChangedFile::counts))
}
