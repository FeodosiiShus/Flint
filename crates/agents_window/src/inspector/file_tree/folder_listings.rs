use std::sync::Arc;

use fs::Fs;
use gpui::Task;

use super::rows::{TreeEntry, list_directory};
use super::*;

pub(crate) struct FolderListings {
    folders: HashMap<PathBuf, Listing>,
    tasks: HashMap<PathBuf, Task<()>>,
    outdated: HashSet<PathBuf>,
    expanded: HashSet<PathBuf>,
    pub(super) root: PathBuf,
}

/// What loading the visible children needs from the panel.
pub(crate) struct LoadContext {
    pub(crate) fs: Arc<dyn Fs>,
    pub(crate) edit_directory: Option<PathBuf>,
}

impl FolderListings {
    pub(in crate::inspector) fn new(root: PathBuf) -> Self {
        Self {
            folders: HashMap::default(),
            tasks: HashMap::default(),
            outdated: HashSet::default(),
            expanded: HashSet::default(),
            root,
        }
    }

    pub(in crate::inspector) fn listing(&self, directory: &Path) -> Option<&Listing> {
        self.folders.get(directory)
    }

    pub(in crate::inspector) fn has_folder(&self, path: &Path) -> bool {
        self.folders.contains_key(path)
    }

    pub(in crate::inspector) fn insert_folder(&mut self, path: PathBuf, listing: Listing) {
        self.folders.insert(path, listing);
    }

    pub(in crate::inspector) fn begin_loading(&mut self, directory: &Path) {
        self.folders
            .entry(directory.to_path_buf())
            .or_insert(Listing::Loading);
    }

    pub(in crate::inspector) fn needs_reload(&mut self, directory: &Path) -> bool {
        if self.tasks.contains_key(directory) {
            self.outdated.insert(directory.to_path_buf());
            true
        } else {
            false
        }
    }

    pub(in crate::inspector) fn store_task(&mut self, directory: PathBuf, task: Task<()>) {
        self.tasks.insert(directory, task);
    }

    pub(in crate::inspector) fn finish_task(&mut self, directory: &Path) -> bool {
        self.tasks.remove(directory);
        self.outdated.remove(directory)
    }

    pub(in crate::inspector) fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    pub(in crate::inspector) fn expand(&mut self, path: &Path) {
        self.expanded.insert(path.to_path_buf());
    }

    pub(in crate::inspector) fn collapse(&mut self, path: &Path) -> bool {
        self.expanded.remove(path)
    }

    pub(in crate::inspector) fn expanded_under(&self, directory: &Path) -> Vec<PathBuf> {
        self.expanded
            .iter()
            .filter(|expanded| expanded.starts_with(directory))
            .cloned()
            .collect()
    }

    pub(in crate::inspector) fn collapse_all(&mut self) {
        self.expanded.clear();
    }

    pub(in crate::inspector) fn any_loading(&self) -> bool {
        self.folders
            .values()
            .any(|listing| matches!(listing, Listing::Loading))
    }

    pub(in crate::inspector) fn reset(&mut self, root: PathBuf) {
        self.root = root;
        self.folders.clear();
        self.tasks.clear();
        self.outdated.clear();
        self.expanded.clear();
    }

    pub(in crate::inspector) fn contains_directory_entry(&self, path: &Path) -> bool {
        self.folders.values().any(|listing| match listing {
            Listing::Loaded(entries) => entries
                .iter()
                .any(|entry| entry.path == path && entry.is_dir),
            Listing::Loading | Listing::Failed(_) => false,
        })
    }

    pub(in crate::inspector) fn load(
        &mut self,
        fs: Arc<dyn Fs>,
        directory: PathBuf,
        cx: &mut Context<Inspector>,
    ) {
        self.begin_loading(&directory);
        if self.needs_reload(&directory) {
            return;
        }
        let listed = cx.background_spawn({
            let directory = directory.clone();
            let fs = fs.clone();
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
                        this.file_tree
                            .listings
                            .load(fs.clone(), directory.clone(), cx);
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
                    let load_context = LoadContext {
                        fs: fs.clone(),
                        edit_directory: this.file_actions.edit().map(|edit| edit.directory.clone()),
                    };
                    this.file_tree
                        .load_visible_children(&load_context, &directory, cx);
                    let __edit = this.file_actions.edit().cloned();
                    let pending_rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
                    this.file_tree.display.finish_pending_reveal(&pending_rows);
                    if holds_one_folder {
                        {
                            let folders = crate::inspector::file_tree::folders_to_watch(
                                &mut this.file_tree,
                                crate::inspector::file_tree::WatchArgs {
                                    changes: &this.changes,
                                    edit: this.file_actions.edit(),
                                    tab_parents: crate::inspector::file_tree::tab_parents(
                                        &this.tabs,
                                    ),
                                },
                            );
                            this.disk_sync.sync_watch(folders, &this.tabs, cx);
                        }
                    }
                    cx.notify();
                })
                .log_err();
            }
        });
        self.store_task(directory, task);
    }

    pub(in crate::inspector) fn rename_paths(&mut self, moved: &dyn Fn(&Path) -> Option<PathBuf>) {
        let old_expanded = self
            .expanded
            .iter()
            .filter(|path| moved(path.as_path()).is_some())
            .cloned()
            .collect::<Vec<_>>();
        let new_expanded = old_expanded
            .iter()
            .filter_map(|path| moved(path.as_path()))
            .collect::<Vec<_>>();
        for path in old_expanded {
            self.expanded.remove(&path);
        }
        self.expanded.extend(new_expanded);
        let old_folders = self
            .folders
            .keys()
            .filter(|path| moved(path.as_path()).is_some())
            .cloned()
            .collect::<Vec<_>>();
        for old in old_folders {
            if let Some(mut listing) = self.folders.remove(&old)
                && let Some(new) = moved(&old)
            {
                if let Listing::Loaded(entries) = &mut listing {
                    for entry in entries {
                        if let Some(path) = moved(&entry.path) {
                            entry.path = path;
                        }
                    }
                }
                self.folders.insert(new, listing);
            }
        }
    }
}

pub(in crate::inspector) fn expanded_folders(listings: &FolderListings) -> Vec<PathBuf> {
    listings.expanded.iter().cloned().collect()
}

pub(in crate::inspector) fn directory_entries(
    listings: &FolderListings,
    deleted: &DeletedFiles,
    directory: &Path,
) -> (Vec<TreeEntry>, Option<gpui::SharedString>, bool) {
    let (deleted_files, deleted_dirs) = deleted.children_in(directory);
    let mut entries = Vec::new();
    let mut failed = None;
    let mut loading = false;
    match listings.listing(directory) {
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
    (entries, failed, loading)
}

pub(in crate::inspector) struct OnlyChild<'a> {
    pub(in crate::inspector) listings: &'a FolderListings,
    pub(in crate::inspector) deleted: &'a DeletedFiles,
    pub(in crate::inspector) ignored: &'a IgnoredFiles,
}

pub(in crate::inspector) fn only_folder_child(
    parts: OnlyChild<'_>,
    current: &Path,
) -> Option<TreeEntry> {
    let OnlyChild {
        listings,
        deleted,
        ignored,
    } = parts;
    let (deleted_files, deleted_dirs) = deleted.children_in(current);
    if !deleted_files.is_empty() || !deleted_dirs.is_empty() {
        return None;
    }
    let Listing::Loaded(entries) = listings.listing(current)? else {
        return None;
    };
    let [only] = entries.as_slice() else {
        return None;
    };
    if only.is_dir && !ignored.is_ignored(&only.path) {
        Some(only.clone())
    } else {
        None
    }
}

pub(in crate::inspector) fn only_child_path(entries: &[TreeEntry]) -> Option<PathBuf> {
    let [only] = entries else { return None };
    only.is_dir.then(|| only.path.clone())
}

pub(in crate::inspector) struct VisibleArgs<'a> {
    pub(in crate::inspector) root: &'a Path,
    pub(in crate::inspector) edit_directory: Option<&'a Path>,
}

pub(in crate::inspector) struct VisibleChildren<'a> {
    pub(in crate::inspector) directory: &'a Path,
    pub(in crate::inspector) entries: &'a [TreeEntry],
    pub(in crate::inspector) args: VisibleArgs<'a>,
}

pub(in crate::inspector) fn visible_children_to_load(
    listings: &FolderListings,
    request: VisibleChildren<'_>,
) -> Vec<PathBuf> {
    let VisibleChildren {
        directory,
        entries,
        args,
    } = request;
    if let Some(child) = only_child_path(entries) {
        return if listings.has_folder(&child) {
            Vec::new()
        } else {
            vec![child]
        };
    }
    let visible = directory == args.root
        || listings.is_expanded(directory)
        || args
            .edit_directory
            .is_some_and(|edit| edit.starts_with(directory));
    if !visible {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| entry.is_dir && !listings.has_folder(&entry.path))
        .map(|entry| entry.path.clone())
        .collect()
}

pub(in crate::inspector) fn ancestors_to_expand(root: &Path, directory: &Path) -> Vec<PathBuf> {
    let mut ancestors = Vec::new();
    let mut ancestor = directory.parent();
    while let Some(folder) = ancestor {
        if folder == root || !folder.starts_with(root) {
            break;
        }
        ancestors.push(folder.to_path_buf());
        ancestor = folder.parent();
    }
    ancestors
}
