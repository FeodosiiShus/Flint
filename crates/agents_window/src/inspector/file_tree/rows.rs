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

    pub(super) fn is_plain_path(&self, path: &Path) -> bool {
        self.path() == Some(path) && !self.is_name_edit()
    }

    pub(super) fn is_expanded_directory(&self) -> bool {
        matches!(self, Self::Directory { expanded: true, .. })
    }
}

struct EmptyState<'a> {
    failed: &'a Option<SharedString>,
    loading: bool,
    depth: usize,
}

struct TailState<'a> {
    start: usize,
    edit_here: bool,
    edit_placed: bool,
    loading: bool,
    depth: usize,
    context: &'a CollectContext<'a>,
}

struct DirDepth<'a> {
    path: &'a Path,
    depth: usize,
}

struct CollectContext<'a> {
    auto_fold: bool,
    edit_directory: Option<&'a Path>,
    edit_replaces: Option<&'a Path>,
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
        if let Some(rows) = self.file_tree.display.cached_rows() {
            return rows;
        }
        let mut rows = Vec::new();
        if self.file_tree.filter.has_query() {
            self.collect_matches(&mut rows);
        } else if self.file_tree.settings.is_changed_only() {
            self.collect_changed_only_rows(&mut rows);
        } else {
            let auto_fold = self.file_tree.settings.auto_fold_dirs();
            let edit_directory = self.name_edit().map(|edit| edit.directory.clone());
            let edit_replaces = self.name_edit().and_then(|edit| edit.replaces.clone());
            let context = CollectContext {
                auto_fold,
                edit_directory: edit_directory.as_deref(),
                edit_replaces: edit_replaces.as_deref(),
            };
            self.collect_tree_rows(
                DirDepth {
                    path: &self.directory,
                    depth: 0,
                },
                &context,
                &mut rows,
            );
        }
        let rows = Rc::<[TreeRow]>::from(rows);
        self.file_tree.display.store_rows(rows.clone());
        rows
    }

    fn collect_tree_rows(
        &self,
        at: DirDepth<'_>,
        context: &CollectContext<'_>,
        rows: &mut Vec<TreeRow>,
    ) {
        let directory = at.path;
        let depth = at.depth;
        let start = rows.len();
        let edit_here = context.edit_directory == Some(directory);
        let mut edit_placed = push_initial_edit(InitialEdit { edit_here, depth }, context, rows);

        let (mut entries, failed, loading) = folder_listings::directory_entries(
            &self.file_tree.listings,
            &self.file_tree.deleted,
            directory,
        );
        sort_entries(&mut entries);

        if entries.is_empty()
            && !edit_placed
            && push_empty_state(
                EmptyState {
                    failed: &failed,
                    loading,
                    depth,
                },
                rows,
            )
        {
            return;
        }

        for entry in entries {
            match entry_row(
                &self.file_tree,
                EntryArgs {
                    entry,
                    depth,
                    context,
                },
                rows,
            ) {
                EntryOutcome::EditPlaced => edit_placed = true,
                EntryOutcome::Recurse(path) => {
                    self.collect_tree_rows(
                        DirDepth {
                            path: &path,
                            depth: depth + 1,
                        },
                        context,
                        rows,
                    );
                }
                EntryOutcome::Done => {}
            }
        }

        finish_tree_rows(
            TailState {
                start,
                edit_here,
                edit_placed,
                loading,
                depth,
                context,
            },
            rows,
        );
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
                if ancestor == self.directory || !ancestor.starts_with(&self.directory) {
                    break;
                }
                if self.file_tree.listings.has_folder(ancestor) {
                    folders.insert(ancestor.to_path_buf());
                }
            }
        }
        folders
    }

    fn collect_changed_only_rows(&self, rows: &mut Vec<TreeRow>) {
        let edit_directory = self.name_edit().map(|edit| edit.directory.clone());
        let edit_replaces = self.name_edit().and_then(|edit| edit.replaces.clone());
        if self.changes.is_empty() {
            if edit_directory.as_deref() == Some(self.directory.as_path())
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
        for change in &self.changes {
            let path = &change.diff.path;
            files.insert(path.clone());
            let mut ancestor = path.parent();
            while let Some(directory) = ancestor {
                if directory == self.directory || !directory.starts_with(&self.directory) {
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
            DirDepth {
                path: &self.directory,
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
        at: DirDepth<'_>,
        collect: ChangedCollect<'_>,
        rows: &mut Vec<TreeRow>,
    ) {
        let ChangedCollect { layout, context } = collect;
        let directory = at.path;
        let depth = at.depth;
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
                DirDepth {
                    path: &child,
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
            let deleted = self.file_tree.deleted.contains(&path);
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
        self.file_tree.change_status(path)
    }

    pub(crate) fn changed_count(&self, directory: &Path) -> usize {
        self.file_tree.changed_count(directory)
    }

    pub(crate) fn change_counts(&self, path: &Path) -> (Option<usize>, Option<usize>) {
        self.file_tree.change_counts(path)
    }

    pub(crate) fn total_line_counts(&self) -> Option<(usize, usize)> {
        total_line_counts(&self.changes)
    }

    pub(crate) fn load_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        self.file_tree.listings.begin_loading(&directory);
        if self.file_tree.listings.needs_reload(&directory) {
            return;
        }
        let fs = self.fs.clone();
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
                    if this.file_tree.listings.finish_task(&directory) {
                        this.load_directory(directory.clone(), cx);
                    }
                    if this.file_tree.listings.listing(&directory) == Some(&listing) {
                        return;
                    }
                    let holds_one_folder = matches!(
                        &listing,
                        Listing::Loaded(entries)
                            if matches!(entries.as_slice(), [only] if only.is_dir)
                    );
                    this.file_tree
                        .listings
                        .insert_folder(directory.clone(), listing);
                    this.file_tree.display.invalidate_rows();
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
        self.file_tree.listings.store_task(directory, task);
    }

    fn load_visible_directory_children(&mut self, directory: &Path, cx: &mut Context<Self>) {
        if !self.file_tree.settings.auto_fold_dirs() {
            return;
        }
        let entries = match self.file_tree.listings.listing(directory) {
            Some(Listing::Loaded(entries)) => entries.clone(),
            _ => return,
        };
        let edit_directory = self.name_edit().map(|edit| edit.directory.clone());
        let root = self.directory.clone();
        for child in folder_listings::visible_children_to_load(
            &self.file_tree.listings,
            VisibleChildren {
                directory,
                entries: &entries,
                args: VisibleArgs {
                    root: &root,
                    edit_directory: edit_directory.as_deref(),
                },
            },
        ) {
            self.load_directory(child, cx);
        }
    }

    pub(crate) fn toggle_directory(&mut self, directory: PathBuf, cx: &mut Context<Self>) {
        if !self.file_tree.listings.collapse(&directory) {
            let mut shown = self.file_tree.listings.expanded_under(&directory);
            shown.push(directory.clone());
            for directory in shown {
                self.load_directory(directory, cx);
            }
            self.file_tree.listings.expand(&directory);
        }
        self.sync_disk_watch(cx);
        self.file_tree.display.invalidate_rows();
        cx.notify();
    }

    pub(crate) fn show_folder(&mut self, folder: Folder, cx: &mut Context<Self>) {
        let directory = self.directory.clone();
        self.file_tree
            .listings
            .insert_folder(directory.clone(), Listing::Loaded(folder.0));
        self.file_tree.display.invalidate_rows();
        self.load_visible_directory_children(&directory, cx);
    }

    pub(crate) fn check_deleted_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let without_text = self
            .changes
            .iter()
            .filter(|change| change.diff.old_text.is_some() && change.diff.new_text.is_empty())
            .map(|change| change.diff.path.clone())
            .collect::<Vec<_>>();
        if without_text.is_empty() {
            let (had_deleted, tree_changed) = self.file_tree.deleted.clear_after_empty_check();
            if tree_changed {
                self.file_tree.display.invalidate_rows();
            }
            if had_deleted {
                let changes = self.changes.clone();
                let deleted_files = self.file_tree.deleted.snapshot();
                let changes_view = self.changes_view.clone();
                changes_view.update(cx, |view, cx| {
                    view.set_changes(&changes, &deleted_files, window, cx);
                });
            }
            return;
        }
        let unchecked_files = self
            .file_tree
            .deleted
            .unchecked_excluding_checked(&without_text);
        if self.file_tree.deleted.set_unchecked(unchecked_files) {
            self.file_tree.display.invalidate_rows();
        }
        let fs = self.fs.clone();
        let check_task = cx.spawn_in(window, async move |this, cx| {
            let deleted_files = collect_deleted(&fs, &without_text).await;
            this.update_in(cx, |this, window, cx| {
                let checked: HashSet<PathBuf> = without_text.iter().cloned().collect();
                let changed = this
                    .file_tree
                    .deleted
                    .apply_check_result(deleted_files, checked);
                if changed {
                    this.file_tree.display.invalidate_rows();
                    let changes = this.changes.clone();
                    let deleted_files = this.file_tree.deleted.snapshot();
                    let changes_view = this.changes_view.clone();
                    changes_view.update(cx, |view, cx| {
                        view.set_changes(&changes, &deleted_files, window, cx);
                    });
                    cx.notify();
                }
            })
            .log_err();
        });
        self.file_tree.deleted.store_check_task(check_task);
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

async fn collect_deleted(fs: &std::sync::Arc<dyn Fs>, paths: &[PathBuf]) -> HashSet<PathBuf> {
    let mut deleted_files = HashSet::default();
    for path in paths {
        if matches!(fs.metadata(path).await, Ok(None)) {
            deleted_files.insert(path.clone());
        }
    }
    deleted_files
}

fn push_empty_state(state: EmptyState<'_>, rows: &mut Vec<TreeRow>) -> bool {
    let EmptyState {
        failed,
        loading,
        depth,
    } = state;
    if let Some(error) = failed {
        rows.push(TreeRow::Message {
            text: error.clone(),
            depth,
        });
        return true;
    }
    if loading {
        rows.push(TreeRow::Loading {
            text: "Loading…",
            depth,
        });
        return true;
    }
    false
}

fn finish_tree_rows(tail: TailState<'_>, rows: &mut Vec<TreeRow>) {
    let TailState {
        start,
        edit_here,
        edit_placed,
        loading,
        depth,
        context,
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

struct EntryArgs<'a> {
    entry: TreeEntry,
    depth: usize,
    context: &'a CollectContext<'a>,
}

enum EntryOutcome {
    EditPlaced,
    Recurse(PathBuf),
    Done,
}

fn entry_row(tree: &FileTree, args: EntryArgs<'_>, rows: &mut Vec<TreeRow>) -> EntryOutcome {
    let EntryArgs {
        entry,
        depth,
        context,
    } = args;
    if context.edit_replaces == Some(entry.path.as_path()) {
        rows.push(TreeRow::NameEdit {
            path: Some(entry.path),
            depth,
        });
        return EntryOutcome::EditPlaced;
    }
    if entry.is_dir {
        let (display_name, chain) = folded_chain_for(
            tree,
            FoldArgs {
                path: &entry.path,
                auto_fold: context.auto_fold,
                edit_directory: context.edit_directory,
            },
        );
        let path = chain.last().cloned().unwrap_or_else(|| entry.path.clone());
        let expanded = tree.listings.is_expanded(&path)
            || context
                .edit_directory
                .is_some_and(|edit| edit.starts_with(&path));
        let ignored = tree.listings.is_ignored(&path);
        let changed_count = tree.changed_count(&path);
        rows.push(TreeRow::Directory {
            path: path.clone(),
            depth,
            expanded,
            changed: changed_count > 0,
            changed_count,
            display_name,
            ignored,
        });
        return if expanded {
            EntryOutcome::Recurse(path)
        } else {
            EntryOutcome::Done
        };
    }
    if !tree.deleted.is_unchecked(&entry.path) {
        rows.push(row_for(tree, entry, depth));
    }
    EntryOutcome::Done
}

fn row_for(tree: &FileTree, entry: TreeEntry, depth: usize) -> TreeRow {
    let status = tree.change_status(&entry.path);
    let ignored = tree.listings.is_ignored(&entry.path);
    let deleted = tree.deleted.contains(&entry.path);
    let (added, removed) = tree.change_counts(&entry.path);
    TreeRow::File {
        path: entry.path,
        depth,
        status,
        ignored,
        deleted,
        added,
        removed,
    }
}

struct FoldArgs<'a> {
    path: &'a Path,
    auto_fold: bool,
    edit_directory: Option<&'a Path>,
}

fn folded_chain_for(tree: &FileTree, args: FoldArgs<'_>) -> (SharedString, Vec<PathBuf>) {
    let FoldArgs {
        path,
        auto_fold,
        edit_directory,
    } = args;
    let mut chain = vec![path.to_path_buf()];
    let mut display = file_name(path);
    if auto_fold {
        while let Some(current) = chain.last().map(|path| path.clone()) {
            if Some(current.as_path()) == edit_directory {
                break;
            }
            let current = &current;
            let Some(only) =
                folder_listings::only_folder_child(&tree.listings, &tree.deleted, current)
            else {
                break;
            };
            display.push('/');
            display.push_str(&file_name(&only.path));
            chain.push(only.path);
        }
    }
    (display.into(), chain)
}

struct InitialEdit {
    edit_here: bool,
    depth: usize,
}

fn push_initial_edit(
    initial: InitialEdit,
    context: &CollectContext<'_>,
    rows: &mut Vec<TreeRow>,
) -> bool {
    let InitialEdit { edit_here, depth } = initial;
    if edit_here && context.edit_replaces.is_none() {
        rows.push(TreeRow::NameEdit { path: None, depth });
        return true;
    }
    false
}
