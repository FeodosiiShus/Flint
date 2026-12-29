use std::path::{Path, PathBuf};

use fs::Fs;

pub(super) async fn resolve_symlinks(fs: &dyn Fs, path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(resolved) = fs.canonicalize(ancestor).await
            && let Ok(rest) = path.strip_prefix(ancestor)
        {
            return if rest.as_os_str().is_empty() {
                resolved
            } else {
                resolved.join(rest)
            };
        }
    }
    path.to_path_buf()
}
