use std::path::{Path, PathBuf};

use gpui::Modifiers;

use super::rows::TreeRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryActivation {
    ToggleDirectory,
    OpenFile,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExpandOutcome {
    Expand,
    FocusNext,
    OpenFile,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CollapseOutcome {
    Collapse,
    FocusParent(usize),
    Nothing,
}

pub(super) fn selectable_paths_indexed(rows: &[TreeRow]) -> Vec<(usize, PathBuf)> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| !row.is_name_edit())
        .filter_map(|(index, row)| Some((index, row.path()?.to_path_buf())))
        .collect()
}

pub(super) fn selected_entry_kind(rows: &[TreeRow], focused: &Path) -> EntryActivation {
    rows.iter()
        .find(|row| row.path() == Some(focused) && !row.is_name_edit())
        .map_or(EntryActivation::Nothing, |row| {
            if row.is_directory() {
                EntryActivation::ToggleDirectory
            } else {
                EntryActivation::OpenFile
            }
        })
}

pub(super) fn expand_outcome(rows: &[TreeRow], focused: &Path) -> ExpandOutcome {
    let Some(row) = rows.iter().find(|row| row.is_plain_path(focused)) else {
        return ExpandOutcome::Nothing;
    };
    match row {
        TreeRow::Directory {
            expanded: false, ..
        } => ExpandOutcome::Expand,
        TreeRow::Directory { .. } => ExpandOutcome::FocusNext,
        TreeRow::File { .. } | TreeRow::Match { .. } => ExpandOutcome::OpenFile,
        TreeRow::NameEdit { .. } | TreeRow::Message { .. } | TreeRow::Loading { .. } => {
            ExpandOutcome::Nothing
        }
    }
}

pub(super) fn collapse_outcome(rows: &[TreeRow], focused: &Path) -> CollapseOutcome {
    let Some(index) = rows.iter().position(|row| row.is_plain_path(focused)) else {
        return CollapseOutcome::Nothing;
    };
    if rows.get(index).is_some_and(TreeRow::is_expanded_directory) {
        CollapseOutcome::Collapse
    } else if let Some(parent) = parent_row_index(rows, index, focused) {
        CollapseOutcome::FocusParent(parent)
    } else {
        CollapseOutcome::Nothing
    }
}

fn parent_row_index(rows: &[TreeRow], index: usize, path: &Path) -> Option<usize> {
    rows.get(..index)?
        .iter()
        .enumerate()
        .rev()
        .find_map(|(candidate, row)| match row {
            TreeRow::Directory {
                path: directory, ..
            } if path.starts_with(directory) && directory.as_path() != path => Some(candidate),
            _ => None,
        })
}

pub(super) fn focus_at(rows: &[TreeRow], index: usize) -> Option<PathBuf> {
    rows.get(index)
        .and_then(TreeRow::path)
        .map(Path::to_path_buf)
}

pub(super) fn row_index_of(rows: &[TreeRow], path: &Path) -> Option<usize> {
    rows.iter().position(|row| row.is_plain_path(path))
}

pub(crate) struct ClickRow {
    pub(super) rows: std::rc::Rc<[TreeRow]>,
    pub(super) path: PathBuf,
    pub(super) modifiers: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickOutcome {
    Marked,
    ToggleDirectory,
    OpenFile,
}
