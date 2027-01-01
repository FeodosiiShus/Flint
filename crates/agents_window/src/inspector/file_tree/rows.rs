use collections::BTreeSet;

use anyhow::Result;
use fs::Fs;
use gpui::SharedString;
use ui::Color;

use super::*;
use crate::inspector::file_actions::name_field::NameEdit;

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

enum EntryOutcome {
    EditPlaced,
    Recurse(PathBuf),
    Done,
}

struct EntryArgs {
    entry: TreeEntry,
    depth: usize,
    context: Rc<CollectContext>,
}

fn entry_row(tree: &FileTree, args: EntryArgs, rows: &mut Vec<TreeRow>) -> EntryOutcome {
    let EntryArgs {
        entry,
        depth,
        context,
    } = args;
    if context.edit_replaces.as_deref() == Some(entry.path.as_path()) {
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
                edit_directory: context.edit_directory.as_deref(),
            },
        );
        let path = chain.last().cloned().unwrap_or_else(|| entry.path.clone());
        let expanded = tree.listings.is_expanded(&path)
            || context
                .edit_directory
                .as_ref()
                .is_some_and(|edit| edit.starts_with(&path));
        let ignored = tree.ignored.is_ignored(&path);
        let changed_count = tree.change_stats.folder_count(&path);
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
    let status = tree.status_of(&entry.path);
    let ignored = tree.ignored.is_ignored(&entry.path);
    let deleted = tree.deleted.contains(&entry.path);
    let (added, removed) = tree.change_stats.counts(&entry.path);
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
            let Some(only) = folder_listings::only_folder_child(
                folder_listings::OnlyChild {
                    listings: &tree.listings,
                    deleted: &tree.deleted,
                    ignored: &tree.ignored,
                },
                current,
            ) else {
                break;
            };
            display.push('/');
            display.push_str(&file_name(&only.path));
            chain.push(only.path);
        }
    }
    (display.into(), chain)
}

pub(super) struct CollectContext {
    pub(super) auto_fold: bool,
    pub(super) edit_directory: Option<PathBuf>,
    pub(super) edit_replaces: Option<PathBuf>,
}

pub(super) struct CollectArgs<'a> {
    pub(super) tree: &'a FileTree,
    pub(super) directory: &'a Path,
    pub(super) depth: usize,
    pub(super) context: Rc<CollectContext>,
}

pub(super) fn collect_tree_rows(args: CollectArgs<'_>, rows: &mut Vec<TreeRow>) {
    let CollectArgs {
        tree,
        directory,
        depth,
        context,
    } = args;
    let context = &context;
    let start = rows.len();
    let edit_here = context.edit_directory.as_deref() == Some(directory);
    let mut edit_placed = false;
    if edit_here && context.edit_replaces.is_none() {
        rows.push(TreeRow::NameEdit { path: None, depth });
        edit_placed = true;
    }
    let (mut entries, failed, loading) =
        folder_listings::directory_entries(&tree.listings, &tree.deleted, directory);
    sort_entries(&mut entries);
    if entries.is_empty()
        && !edit_placed
        && push_empty_row(
            EmptyRow {
                failed: &failed,
                loading,
                depth,
            },
            rows,
        )
    {
        return;
    }
    edit_placed |= collect_entries(
        EntriesArgs {
            tree,
            entries,
            depth,
            context: context.clone(),
        },
        rows,
    );
    finish_rows(
        FinishArgs {
            start,
            edit_here,
            edit_placed,
            loading,
            depth,
            replaces: context.edit_replaces.clone(),
        },
        rows,
    );
}

struct EmptyRow<'a> {
    failed: &'a Option<SharedString>,
    loading: bool,
    depth: usize,
}

struct EntriesArgs<'a> {
    tree: &'a FileTree,
    entries: Vec<TreeEntry>,
    depth: usize,
    context: Rc<CollectContext>,
}

fn collect_entries(args: EntriesArgs<'_>, rows: &mut Vec<TreeRow>) -> bool {
    let EntriesArgs {
        tree,
        entries,
        depth,
        context,
    } = args;
    let mut edit_placed = false;
    for entry in entries {
        match entry_row(
            tree,
            EntryArgs {
                entry,
                depth,
                context: context.clone(),
            },
            rows,
        ) {
            EntryOutcome::EditPlaced => edit_placed = true,
            EntryOutcome::Recurse(path) => collect_tree_rows(
                CollectArgs {
                    tree,
                    directory: &path,
                    depth: depth + 1,
                    context: context.clone(),
                },
                rows,
            ),
            EntryOutcome::Done => {}
        }
    }
    edit_placed
}

fn push_empty_row(state: EmptyRow<'_>, rows: &mut Vec<TreeRow>) -> bool {
    let EmptyRow {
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
            text: "Loading\u{2026}",
            depth,
        });
        return true;
    }
    false
}

struct FinishArgs {
    start: usize,
    edit_here: bool,
    edit_placed: bool,
    loading: bool,
    depth: usize,
    replaces: Option<PathBuf>,
}

fn finish_rows(args: FinishArgs, rows: &mut Vec<TreeRow>) {
    if args.edit_here && args.replaces.is_some() && !args.edit_placed {
        rows.insert(
            args.start,
            TreeRow::NameEdit {
                path: args.replaces,
                depth: args.depth,
            },
        );
    }
    if args.loading {
        rows.push(TreeRow::Loading {
            text: "Loading\u{2026}",
            depth: args.depth,
        });
    }
}

pub(super) struct ChangedOnlyArgs<'a> {
    pub(super) tree: &'a FileTree,
    pub(super) changes: &'a [ChangedFile],
    pub(super) edit: Option<&'a NameEdit>,
}

pub(super) fn collect_changed_only_rows(args: ChangedOnlyArgs<'_>, rows: &mut Vec<TreeRow>) {
    let ChangedOnlyArgs {
        tree,
        changes,
        edit,
    } = args;
    let edit_directory = edit.map(|e| e.directory.clone());
    let edit_replaces = edit.and_then(|e| e.replaces.clone());
    let root = &tree.listings.root;
    if changes.is_empty() {
        if edit_directory.as_deref() == Some(root.as_path()) && edit_replaces.is_none() {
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
    for change in changes {
        let path = &change.diff.path;
        files.insert(path.clone());
        let mut ancestor = path.parent();
        while let Some(directory) = ancestor {
            if directory == root.as_path() || !directory.starts_with(root.as_path()) {
                break;
            }
            directories.insert(directory.to_path_buf());
            ancestor = directory.parent();
        }
    }
    let context = CollectContext {
        auto_fold: false,
        edit_directory,
        edit_replaces,
    };
    let layout = ChangedLayout {
        directories: &directories,
        files: &files,
    };
    collect_changed_directory(
        ChangedDirArgs {
            tree,
            directory: root,
            depth: 0,
            layout: &layout,
            context: Rc::new(context),
        },
        rows,
    );
}

struct ChangedDirArgs<'a> {
    tree: &'a FileTree,
    directory: &'a Path,
    depth: usize,
    layout: &'a ChangedLayout<'a>,
    context: Rc<CollectContext>,
}

fn collect_changed_directory(args: ChangedDirArgs<'_>, rows: &mut Vec<TreeRow>) {
    let ChangedDirArgs {
        tree,
        directory,
        depth,
        layout,
        context,
    } = args;
    let context = &context;
    if context.edit_directory.as_deref() == Some(directory) && context.edit_replaces.is_none() {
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
        rows.push(TreeRow::Directory {
            display_name: file_name(&child).into(),
            path: child.clone(),
            depth,
            expanded: true,
            changed: true,
            changed_count: tree.change_stats.folder_count(&child),
            ignored: tree.ignored.is_ignored(&child),
        });
        collect_changed_directory(
            ChangedDirArgs {
                tree,
                directory: &child,
                depth: depth + 1,
                layout,
                context: context.clone(),
            },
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
        if context.edit_replaces.as_deref() == Some(path.as_path()) {
            rows.push(TreeRow::NameEdit {
                path: Some(path),
                depth,
            });
            continue;
        }
        let (added, removed) = tree.change_stats.counts(&path);
        rows.push(TreeRow::File {
            path: path.clone(),
            depth,
            status: tree.status_of(&path),
            ignored: tree.ignored.is_ignored(&path),
            deleted: tree.deleted.contains(&path),
            added,
            removed,
        });
    }
}

struct ChangedLayout<'a> {
    directories: &'a BTreeSet<PathBuf>,
    files: &'a BTreeSet<PathBuf>,
}
