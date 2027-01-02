//! Finds open files again that were renamed or moved.

use std::collections::VecDeque;

use super::*;

/// Tells a file from others, whatever its name is. Systems give the inode of a deleted file to a
/// new one, so it isn't enough alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct FileIdentity {
    inode: u64,
    modified: fs::MTime,
}

impl FileIdentity {
    pub fn of(metadata: &fs::Metadata) -> Self {
        Self {
            inode: metadata.inode,
            modified: metadata.mtime,
        }
    }
}

#[derive(Clone)]
pub(super) struct MovedFile {
    pub(super) path: PathBuf,
    pub(super) identity: FileIdentity,
}

impl MovedFile {
    pub(super) fn new(path: PathBuf, identity: FileIdentity) -> Self {
        Self { path, identity }
    }
}

struct SearchResult {
    found: HashMap<PathBuf, PathBuf>,
    missing: Vec<MovedFile>,
}

pub(super) enum MovedOutcome {
    Found { file: MovedFile, moved_to: PathBuf },
    Missing(MovedFile),
}

/// The open files that are looked for. All that went missing during a search share the next one.
#[derive(Default)]
pub(super) struct MovedFiles {
    missing: Vec<MovedFile>,
    search: Option<Task<()>>,
}

impl MovedFiles {
    /// The tab keeps its text until the search has ended. The file is read then.
    pub(super) fn look_for_moved_file(
        &mut self,
        file: MovedFile,
        fs: Arc<dyn Fs>,
        directory: PathBuf,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        self.missing.push(file);
        if self.search.is_none() {
            self.search_moved_files(directory, fs, window, cx);
        }
    }

    fn search_moved_files(
        &mut self,
        directory: PathBuf,
        fs: Arc<dyn Fs>,
        window: &mut Window,
        cx: &mut Context<Inspector>,
    ) {
        let missing = std::mem::take(&mut self.missing);
        if missing.is_empty() {
            return;
        }
        let search = cx.background_spawn(find_moved_files(fs, directory, missing.clone()));
        let task = cx.spawn_in(window, async move |inspector, cx| {
            let found = search.await;
            inspector
                .update_in(cx, |inspector, window, cx| {
                    let outcomes = inspector
                        .disk_sync
                        .moved_files
                        .finish_search(SearchResult { found, missing });
                    let focus_handle = inspector.focus_handle.clone();
                    {
                        let (disk_sync, _disk_refresh, mut parts) = disk_parts!(inspector);
                        disk_sync.apply_moved_files(
                            &mut parts,
                            outcomes,
                            &focus_handle,
                            window,
                            cx,
                        );
                    }
                    let directory = inspector.directory.clone();
                    let fs = inspector.fs.clone();
                    inspector
                        .disk_sync
                        .moved_files
                        .search_moved_files(directory, fs, window, cx);
                })
                .log_err();
        });
        self.search = Some(task);
    }

    /// The search ended: says for each file that went missing where it is now, or that it is
    /// gone.
    fn finish_search(&mut self, result: SearchResult) -> Vec<MovedOutcome> {
        self.search = None;
        let SearchResult { found, missing } = result;
        missing
            .into_iter()
            .map(|file| match found.get(&file.path) {
                Some(moved_to) => MovedOutcome::Found {
                    moved_to: moved_to.clone(),
                    file,
                },
                None => MovedOutcome::Missing(file),
            })
            .collect()
    }
}

/// Where the `missing` files are now. Looks into their old folders first, as most are only
/// renamed, and then through the session's folder.
async fn find_moved_files(
    fs: Arc<dyn Fs>,
    session_folder: PathBuf,
    missing: Vec<MovedFile>,
) -> HashMap<PathBuf, PathBuf> {
    Search::new(fs, session_folder, missing).run().await
}

struct Search {
    fs: Arc<dyn Fs>,
    missing: Vec<MovedFile>,
    found: HashMap<PathBuf, PathBuf>,
    pending: VecDeque<PathBuf>,
    visited_folders: HashSet<PathBuf>,
    entries: usize,
}

impl Search {
    fn new(fs: Arc<dyn Fs>, session_folder: PathBuf, missing: Vec<MovedFile>) -> Self {
        let mut pending = VecDeque::new();
        for file in &missing {
            if let Some(folder) = file.path.parent()
                && !pending.iter().any(|known| known == folder)
            {
                pending.push_back(folder.to_path_buf());
            }
        }
        pending.push_back(session_folder);
        Self {
            fs,
            missing,
            found: HashMap::default(),
            pending,
            visited_folders: HashSet::default(),
            entries: 0,
        }
    }

    async fn run(mut self) -> HashMap<PathBuf, PathBuf> {
        while self.found.len() < self.missing.len() && self.entries < MAX_WALK_ENTRIES {
            let Some(folder) = self.pending.pop_front() else {
                break;
            };
            if !self.visited_folders.insert(folder.clone()) {
                continue;
            }
            self.scan(&folder).await;
        }
        self.remove_files_back().await;
        self.found
    }

    async fn scan(&mut self, folder: &Path) {
        let Ok(mut listed) = self.fs.read_dir(folder).await else {
            return;
        };
        let mut paths = Vec::new();
        while let Some(path) = listed.next().await {
            paths.extend(path.log_err());
        }
        self.entries += paths.len();
        let metadata = read_metadata(self.fs.as_ref(), &paths).await;
        for (path, metadata) in paths.into_iter().zip(metadata) {
            self.record(path, metadata);
        }
    }

    fn record(&mut self, path: PathBuf, metadata: Option<fs::Metadata>) {
        let Some(metadata) = metadata.filter(|metadata| !metadata.is_symlink) else {
            return;
        };
        if metadata.is_dir {
            if !is_skipped_directory(&path) {
                self.pending.push_back(path);
            }
            return;
        }
        let identity = FileIdentity::of(&metadata);
        for file in &self.missing {
            if file.identity == identity {
                self.found.insert(file.path.clone(), path.clone());
            }
        }
    }

    /// Some programs move a file away for a moment to write it anew.
    async fn remove_files_back(&mut self) {
        let mut moved_away = Vec::new();
        for file in &self.missing {
            if !matches!(self.fs.metadata(&file.path).await, Ok(None)) {
                moved_away.push(file.path.clone());
            }
        }
        for path in moved_away {
            self.found.remove(&path);
        }
    }
}
