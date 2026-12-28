use super::*;

pub(super) fn computed_file(
    relative: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> ComputedDiff {
    ComputedDiff::new(FileDiff {
        path: path(relative),
        old_text: old_text.map(str::to_string),
        new_text: new_text.to_string(),
    })
}

pub(super) fn folder_changes(diffs: Vec<ComputedDiff>) -> FolderChangeSet {
    FolderChangeSet {
        versions: vec![1; diffs.len()],
        diffs,
        state: ChangesState::Read,
    }
}

pub(super) fn changed(
    path: &str,
    old_text: Option<&str>,
    added: usize,
    removed: usize,
) -> ChangedFile {
    let diff = FileDiff {
        path: PathBuf::from(path),
        old_text: old_text.map(ToOwned::to_owned),
        new_text: String::new(),
    };
    ChangedFile {
        renamed_from: None,
        lines: diff.lines().into(),
        place: None,
        diff: Arc::new(diff),
        added,
        removed,
        version: 1,
        state: DiffState::Ready,
    }
}

pub(super) fn changed_file(relative: &str, old_text: Option<&str>, new_text: &str) -> ChangedFile {
    let computed = ComputedDiff::new(FileDiff {
        path: path(relative),
        old_text: old_text.map(str::to_string),
        new_text: new_text.to_string(),
    });
    ChangedFile {
        renamed_from: None,
        diff: computed.file,
        lines: computed.lines,
        place: computed.place,
        added: computed.added,
        removed: computed.removed,
        version: 1,
        state: computed.state,
    }
}
