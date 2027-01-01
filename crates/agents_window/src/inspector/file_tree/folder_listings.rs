use std::sync::Arc;

use fs::Fs;
use gpui::Task;

use super::ignore::ignored_paths;
use super::rows::TreeEntry;
use super::*;

pub(in crate::inspector) struct FolderListings {
    folders: HashMap<PathBuf, Listing>,
    tasks: HashMap<PathBuf, Task<()>>,
    outdated: HashSet<PathBuf>,
    expanded: HashSet<PathBuf>,
    ignored: HashSet<PathBuf>,
    ignored_task: Option<Task<()>>,
}

impl FolderListings {
    pub(in crate::inspector) fn new() -> Self {
        Self {
            folders: HashMap::default(),
            tasks: HashMap::default(),
            outdated: HashSet::default(),
            expanded: HashSet::default(),
            ignored: HashSet::default(),
            ignored_task: None,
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

    pub(in crate::inspector) fn is_ignored(&self, path: &Path) -> bool {
        !self.ignored.is_empty() && path.ancestors().any(|part| self.ignored.contains(part))
    }

    pub(in crate::inspector) fn any_loading(&self) -> bool {
        self.folders
            .values()
            .any(|listing| matches!(listing, Listing::Loading))
    }

    pub(in crate::inspector) fn reset(&mut self) {
        self.folders.clear();
        self.tasks.clear();
        self.outdated.clear();
        self.expanded.clear();
        self.ignored.clear();
        self.ignored_task = None;
    }

    pub(in crate::inspector) fn refresh_ignored(
        &mut self,
        fs: Arc<dyn Fs>,
        root: PathBuf,
        cx: &mut Context<Inspector>,
    ) {
        self.ignored_task = Some(cx.spawn(async move |this, cx| {
            let Some(ignored) = cx
                .background_spawn(async move { ignored_paths(&fs, &root).await })
                .await
            else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.file_tree.listings.set_ignored(ignored) {
                    this.file_tree.display.invalidate_rows();
                    cx.notify();
                }
            })
            .log_err();
        }));
    }

    pub(in crate::inspector) fn contains_directory_entry(&self, path: &Path) -> bool {
        self.folders.values().any(|listing| match listing {
            Listing::Loaded(entries) => entries
                .iter()
                .any(|entry| entry.path == path && entry.is_dir),
            Listing::Loading | Listing::Failed(_) => false,
        })
    }

    pub(in crate::inspector) fn set_ignored(&mut self, ignored: HashSet<PathBuf>) -> bool {
        let changed = self.ignored != ignored;
        self.ignored = ignored;
        changed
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

pub(in crate::inspector) fn only_folder_child(
    listings: &FolderListings,
    deleted: &DeletedFiles,
    current: &Path,
) -> Option<TreeEntry> {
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
    if only.is_dir && !listings.is_ignored(&only.path) {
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
