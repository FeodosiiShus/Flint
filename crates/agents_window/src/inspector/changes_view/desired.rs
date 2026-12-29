use super::*;

pub(super) fn desired_files(
    changes: &[ChangedFile],
    deleted_files: &HashSet<PathBuf>,
    directory: &Path,
) -> Vec<DesiredFile> {
    changes
        .iter()
        .map(|change| {
            let path = change.diff.path.clone();
            let relative = relative_path(&path, directory);
            let sort_prefix = if path.starts_with(directory) { 0 } else { 1 };
            DesiredFile {
                key: PathKey::with_sort_prefix(sort_prefix, relative.clone()),
                relative,
                kind: ChangeKind::of(change, &path, deleted_files),
                note: note_of(change),
                diff: change.diff.clone(),
                path,
                renamed_from: change.renamed_from.clone(),
            }
        })
        .collect()
}
