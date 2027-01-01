use std::path::{Path, PathBuf};

use gpui::Modifiers;

use super::rows::TreeRow;
use super::{FolderListings, TreeDisplay, TreeSelection};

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

pub(crate) struct SelectionParts<'a> {
    pub(crate) selection: &'a mut TreeSelection,
    pub(crate) listings: &'a mut FolderListings,
    pub(crate) display: &'a mut TreeDisplay,
}

pub(crate) fn open_kind(parts: &SelectionParts<'_>, rows: &[TreeRow]) -> EntryActivation {
    match parts.selection.focused() {
        Some(focused) => selected_entry_kind(rows, focused),
        None => EntryActivation::Nothing,
    }
}

pub(crate) fn collapse(parts: &mut SelectionParts<'_>, rows: &[TreeRow]) -> CollapseOutcome {
    let SelectionParts {
        selection,
        listings,
        display,
    } = parts;
    let Some(focused) = selection.focused().map(Path::to_path_buf) else {
        return CollapseOutcome::Nothing;
    };
    let outcome = collapse_outcome(rows, &focused);
    match outcome {
        CollapseOutcome::Collapse => {
            listings.collapse(&focused);
            selection.focus(&focused);
            display.invalidate_rows();
        }
        CollapseOutcome::FocusParent(index) => {
            if let Some(path) = focus_at(rows, index) {
                selection.focus(&path);
                display.scroll_to_item(index, gpui::ScrollStrategy::Nearest);
            }
        }
        CollapseOutcome::Nothing => {}
    }
    outcome
}

pub(crate) fn expand(parts: &mut SelectionParts<'_>, rows: &[TreeRow]) -> ExpandOutcome {
    let SelectionParts {
        selection,
        listings,
        display,
    } = parts;
    let Some(focused) = selection.focused().map(Path::to_path_buf) else {
        return ExpandOutcome::Nothing;
    };
    let outcome = expand_outcome(rows, &focused);
    match outcome {
        ExpandOutcome::Expand => {
            listings.expand(&focused);
            display.invalidate_rows();
        }
        ExpandOutcome::FocusNext => {
            if let Some(index) = row_index_of(rows, &focused)
                && let Some(next) = selection.next_plain_row(rows, index)
            {
                if let Some(path) = focus_at(rows, next) {
                    selection.focus(&path);
                    display.scroll_to_item(next, gpui::ScrollStrategy::Nearest);
                }
            }
        }
        ExpandOutcome::OpenFile | ExpandOutcome::Nothing => {}
    }
    outcome
}

pub(crate) fn click(parts: &mut SelectionParts<'_>, click: ClickRow) -> ClickOutcome {
    let ClickRow {
        rows,
        path,
        modifiers,
    } = click;
    let rows = &rows;
    let path = path.as_path();
    if modifiers.shift {
        parts.selection.focus_marking_range(rows, path);
        return ClickOutcome::Marked;
    }
    if modifiers.secondary() {
        parts.selection.toggle_mark_focus(path);
        return ClickOutcome::Marked;
    }
    parts.selection.select_only(path);
    if selected_entry_kind(rows, path) == EntryActivation::ToggleDirectory {
        ClickOutcome::ToggleDirectory
    } else {
        ClickOutcome::OpenFile
    }
}

pub(crate) fn toggle_directory(
    parts: &mut SelectionParts<'_>,
    directory: &Path,
) -> Option<Vec<PathBuf>> {
    if parts.listings.collapse(directory) {
        parts.display.invalidate_rows();
        return None;
    }
    let mut shown = parts.listings.expanded_under(directory);
    shown.push(directory.to_path_buf());
    parts.listings.expand(directory);
    parts.display.invalidate_rows();
    Some(shown)
}
