use super::*;

/// The work directories of the repositories that stay open beside the new worktree. A repository
/// around a nested selected one does not, or its project would open again with the worktree.
pub(super) fn preserved_repository_paths(
    all: &[Entity<Repository>],
    selected: &[Entity<Repository>],
    cx: &gpui::App,
) -> Vec<PathBuf> {
    let work_directory =
        |repository: &Entity<Repository>| repository.read(cx).work_directory_abs_path.to_path_buf();
    let nested: Vec<PathBuf> = selected
        .iter()
        .filter(|repository| !all.contains(repository))
        .map(work_directory)
        .collect();
    all.iter()
        .filter(|repository| !selected.contains(repository))
        .map(work_directory)
        .filter(|outer| !nested.iter().any(|inner| inner.starts_with(outer)))
        .collect()
}
