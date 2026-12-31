//! The order in which the children of a folder are scanned.

use super::*;

pub(super) fn swap_to_front(child_paths: &mut Vec<PathBuf>, file: &str) {
    let position = child_paths
        .iter()
        .position(|path| path.file_name().is_some_and(|name| name == file));
    if let Some(position) = position {
        let temp = child_paths.remove(position);
        child_paths.insert(0, temp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_to_front_moves_named_child_first_and_skips_paths_without_a_name() {
        // A path without a file name (the root) can appear in a bare list from a
        // caller; it must not panic and must not match.
        let mut paths = vec![
            PathBuf::from("/"),
            PathBuf::from("/work/файл.rs"),
            PathBuf::from("/work/.gitignore"),
            PathBuf::from("/work/🔥.rs"),
        ];
        swap_to_front(&mut paths, GITIGNORE);
        assert_eq!(paths[0], PathBuf::from("/work/.gitignore"));

        swap_to_front(&mut paths, ".git");
        assert_eq!(paths[0], PathBuf::from("/work/.gitignore"));

        let mut root_only = vec![PathBuf::from("/")];
        swap_to_front(&mut root_only, GITIGNORE);
        assert_eq!(root_only, vec![PathBuf::from("/")]);
    }
}
