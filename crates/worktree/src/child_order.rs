//! The order in which the children of a folder are scanned.

use super::*;

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
pub(super) fn swap_to_front(child_paths: &mut Vec<PathBuf>, file: &str) {
    let position = child_paths
        .iter()
        .position(|path| path.file_name().unwrap() == file);
    if let Some(position) = position {
        let temp = child_paths.remove(position);
        child_paths.insert(0, temp);
    }
}
