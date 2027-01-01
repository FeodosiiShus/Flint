use std::sync::Arc;

use collections::HashSet;
use fs::Fs;
use gpui::Context;

use super::*;

const IGNORED_PATHS: [&str; 4] = ["--others", "--ignored", "--exclude-standard", "--directory"];

impl Inspector {
    pub(crate) fn is_ignored(&self, path: &Path) -> bool {
        self.file_tree.listings.is_ignored(path)
    }

    pub(crate) fn refresh_ignored(&mut self, cx: &mut Context<Self>) {
        self.file_tree
            .listings
            .refresh_ignored(self.fs.clone(), self.directory.clone(), cx);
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
