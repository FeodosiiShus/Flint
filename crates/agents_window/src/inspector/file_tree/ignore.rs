use std::sync::Arc;

use collections::HashSet;
use fs::Fs;
use gpui::Context;

use super::*;

const IGNORED_PATHS: [&str; 4] = ["--others", "--ignored", "--exclude-standard", "--directory"];

impl Inspector {
    pub(crate) fn is_ignored(&self, path: &Path) -> bool {
        !self.files.tree.ignored.is_empty()
            && path
                .ancestors()
                .any(|part| self.files.tree.ignored.contains(part))
    }

    pub(crate) fn refresh_ignored(&mut self, cx: &mut Context<Self>) {
        let fs = self.session.fs.clone();
        let root = self.session.directory.clone();
        self.files.tree.ignored_task = Some(cx.spawn(async move |this, cx| {
            let Some(ignored) = cx
                .background_spawn(async move { ignored_paths(&fs, &root).await })
                .await
            else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.files.tree.ignored != ignored {
                    this.files.tree.ignored = ignored;
                    this.files.tree.tree_rows = None;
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
