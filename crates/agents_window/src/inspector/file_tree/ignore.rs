use std::sync::Arc;

use collections::HashSet;
use fs::Fs;
use gpui::{Context, Task};

use super::*;

const IGNORED_PATHS: [&str; 4] = ["--others", "--ignored", "--exclude-standard", "--directory"];

/// The paths git ignores in the session folder.
pub(crate) struct IgnoredFiles {
    paths: HashSet<PathBuf>,
    task: Option<Task<()>>,
}

impl IgnoredFiles {
    pub(super) fn new() -> Self {
        Self {
            paths: HashSet::default(),
            task: None,
        }
    }

    pub(crate) fn is_ignored(&self, path: &Path) -> bool {
        !self.paths.is_empty() && path.ancestors().any(|part| self.paths.contains(part))
    }

    pub(crate) fn clear(&mut self) {
        self.paths.clear();
        self.task = None;
    }

    pub(crate) fn set_paths(&mut self, paths: HashSet<PathBuf>) -> bool {
        let changed = self.paths != paths;
        self.paths = paths;
        changed
    }

    /// Reads the ignored paths again; they are applied to this tree when they arrive.
    pub(crate) fn refresh(&mut self, fs: Arc<dyn Fs>, root: PathBuf, cx: &mut Context<Inspector>) {
        self.task = Some(cx.spawn(async move |this, cx| {
            let Some(ignored) = cx
                .background_spawn(async move { ignored_paths(&fs, &root).await })
                .await
            else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.file_tree.ignored.set_paths(ignored) {
                    this.file_tree.display.invalidate_rows();
                    cx.notify();
                }
            })
            .log_err();
        }));
    }
}

pub(crate) async fn ignored_paths(fs: &Arc<dyn Fs>, root: &Path) -> Option<HashSet<PathBuf>> {
    let paths = mentions::git_listing(fs, root, &IGNORED_PATHS).await?;
    Some(
        paths
            .into_iter()
            .map(|path| root.join(path.trim_end_matches('/')))
            .collect(),
    )
}
