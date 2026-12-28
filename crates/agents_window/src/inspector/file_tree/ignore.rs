use std::sync::Arc;

use collections::HashSet;
use fs::Fs;
use gpui::Context;

use super::*;

const IGNORED_PATHS: [&str; 4] = ["--others", "--ignored", "--exclude-standard", "--directory"];

impl Inspector {
    pub(crate) fn is_ignored(&self, path: &Path) -> bool {
        !self.file_tree.ignored.is_empty()
            && path
                .ancestors()
                .any(|part| self.file_tree.ignored.contains(part))
    }

    pub(crate) fn refresh_ignored(&mut self, cx: &mut Context<Self>) {
        let fs = self.fs.clone();
        let root = self.directory.clone();
        self.file_tree.ignored_task = Some(cx.spawn(async move |this, cx| {
            let ignored = cx
                .background_spawn(async move { ignored_paths(&fs, &root).await })
                .await;
            this.update(cx, |this, cx| {
                if this.file_tree.ignored != ignored {
                    this.file_tree.ignored = ignored;
                    this.file_tree.tree_rows = None;
                    cx.notify();
                }
            })
            .log_err();
        }));
    }
}

pub(crate) async fn ignored_paths(fs: &Arc<dyn Fs>, root: &Path) -> HashSet<PathBuf> {
    mentions::git_listing(fs, root, &IGNORED_PATHS)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|path| root.join(path.trim_end_matches('/')))
        .collect()
}
