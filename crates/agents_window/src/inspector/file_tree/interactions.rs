pub(super) fn bind_tree_actions(
    panel: gpui::Stateful<gpui::Div>,
    cx: &mut Context<Inspector>,
) -> gpui::Stateful<gpui::Div> {
    let panel = panel
        .on_action(cx.listener(|this, _: &CollapseSelectedEntry, window, cx| {
            collapse_selected(this, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ExpandSelectedEntry, window, cx| {
            expand_selected(this, window, cx);
        }))
        .on_action(cx.listener(|this, _: &CollapseAllEntries, _window, cx| {
            collapse_all(this, cx);
        }))
        .on_action(cx.listener(|this, _: &Confirm, window, cx| {
            open_selection(this, window, cx);
        }))
        .on_action(cx.listener(|this, _: &OpenTreeEntry, window, cx| {
            open_selection(this, window, cx);
        }));
    bind_selection_actions(panel, cx)
}

fn bind_selection_actions(
    panel: gpui::Stateful<gpui::Div>,
    cx: &mut Context<Inspector>,
) -> gpui::Stateful<gpui::Div> {
    let panel = panel
        .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
            move_selection(this, cx, |selected, count| {
                selected.map_or(0, |selected| (selected + 1) % count)
            });
        }))
        .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
            move_selection(this, cx, |selected, count| match selected {
                Some(selected) if selected > 0 => selected - 1,
                Some(_) | None => count - 1,
            });
        }))
        .on_action(cx.listener(|this, _: &SelectFirst, _, cx| {
            move_selection(this, cx, |_, _| 0);
        }))
        .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
            move_selection(this, cx, |_, count| count - 1);
        }))
        .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
            move_selection(this, cx, |selected, count| {
                selected.map_or(0, |selected| (selected + 1) % count)
            });
        }))
        .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
            move_selection(this, cx, |selected, count| match selected {
                Some(selected) if selected > 0 => selected - 1,
                Some(_) | None => count - 1,
            });
        }));
    bind_copy_actions(panel, cx)
}

fn bind_copy_actions(
    panel: gpui::Stateful<gpui::Div>,
    cx: &mut Context<Inspector>,
) -> gpui::Stateful<gpui::Div> {
    panel
        .on_action(cx.listener(|this, _: &RenameTreeEntries, window, cx| {
            if let Some(path) = this.file_tree.selection.focused().map(Path::to_path_buf) {
                let parts = ActionParts {
                    tree: &mut this.file_tree,
                    fs: this.disk_sync.fs.clone(),
                    root: this.directory.clone(),
                    changes: this.changes.clone(),
                };
                this.file_actions
                    .rename_paths(parts, vec![path], window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &TrashTreeEntries, window, cx| {
            let paths = this.file_tree.selection.selected_present(&|path: &Path| {
                this.file_tree
                    .deleted
                    .still_present(this.disk_sync.fs.as_ref(), path)
            });
            if !paths.is_empty() {
                let mut parts = ActionParts {
                    tree: &mut this.file_tree,
                    fs: this.disk_sync.fs.clone(),
                    root: this.directory.clone(),
                    changes: this.changes.clone(),
                };
                if let Some(paths) = this.file_actions.trash_paths(&mut parts, paths, window, cx) {
                    crate::inspector::file_actions::follow_ups::confirm_trash(
                        this, paths, window, cx,
                    );
                }
            }
        }))
        .on_action(cx.listener(|this, _: &CopyTreeEntries, _, cx| {
            let paths = this.file_tree.selection.selected_present(&|path: &Path| {
                this.file_tree
                    .deleted
                    .still_present(this.disk_sync.fs.as_ref(), path)
            });
            if !paths.is_empty() {
                this.file_actions.copy_paths(paths, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopyTreePath, _, cx| {
            let paths = this.file_tree.selection.selected_present(&|path: &Path| {
                this.file_tree
                    .deleted
                    .still_present(this.disk_sync.fs.as_ref(), path)
            });
            if !paths.is_empty() {
                this.file_actions.copy_paths(paths, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopyTreeRelativePath, _, cx| {
            let paths = this.file_tree.selection.selected_present(&|path: &Path| {
                this.file_tree
                    .deleted
                    .still_present(this.disk_sync.fs.as_ref(), path)
            });
            if !paths.is_empty() {
                let root = this.directory.clone();
                this.file_actions.copy_relative_paths(&root, paths, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DuplicateTreeEntries, window, cx| {
            let paths = this.file_tree.selection.selected_present(&|path: &Path| {
                this.file_tree
                    .deleted
                    .still_present(this.disk_sync.fs.as_ref(), path)
            });
            if !paths.is_empty() {
                let fs = this.disk_sync.fs.clone();
                this.file_actions.duplicate_paths(fs, paths, window, cx);
            }
        }))
        .on_action(cx.listener(|this, cancel: &menu::Cancel, window, cx| {
            this.file_tree
                .filter
                .cancel_search(&mut this.file_tree.selection, cancel, window, cx);
        }))
        .capture_action(
            cx.listener(|this, _: &MoveLeft, window, cx| capture_move(this, window, cx, true)),
        )
        .capture_action(
            cx.listener(|this, _: &MoveRight, window, cx| capture_move(this, window, cx, false)),
        )
}

use editor::actions::{MoveLeft, MoveRight};
use gpui::{App, Context, Window};
use menu::{Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious};
use zed_actions::editor::{MoveDown, MoveUp};

use super::super::DraggedFiles;
use super::super::messages::status_letter;
use super::keys::{
    CollapseAllEntries, CollapseSelectedEntry, CopyTreeEntries, CopyTreePath, CopyTreeRelativePath,
    DuplicateTreeEntries, ExpandSelectedEntry, OpenTreeEntry, RenameTreeEntries, TrashTreeEntries,
};
use super::selection::{ClickOutcome, ClickRow, CollapseOutcome, EntryActivation, ExpandOutcome};
use super::*;
use crate::inspector::file_actions::ActionParts;
use ui::ListItem;

#[derive(Clone, Copy)]
pub(super) struct RowFlags {
    pub(super) active: bool,
    pub(super) ignored: bool,
    pub(super) deleted: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct RowAppearance {
    pub(super) focused: bool,
    pub(super) marked: bool,
    pub(super) active: bool,
    pub(super) ignored: bool,
    pub(super) deleted: bool,
}

pub(super) struct WrapRow<'a> {
    pub(super) path: &'a Path,
    pub(super) appearance: RowAppearance,
    pub(super) drag_paths: Vec<PathBuf>,
}

pub(super) fn wrap_tree_row(content: AnyElement, row: WrapRow<'_>) -> AnyElement {
    let WrapRow {
        path,
        appearance,
        drag_paths,
    } = row;
    div()
        .w_full()
        .min_w_0()
        .debug_selector(|| "inspector-tree-row".into())
        .when(appearance.focused, |row| {
            row.debug_selector(|| "inspector-tree-selected".into())
        })
        .when(appearance.marked, |row| {
            row.debug_selector(|| "inspector-tree-marked".into())
        })
        .when(appearance.active, |row| {
            row.debug_selector(|| "inspector-tree-active".into())
        })
        .when(appearance.ignored, |row| {
            row.debug_selector(|| "inspector-tree-ignored".into())
        })
        .when(appearance.deleted, |row| {
            row.debug_selector(|| "inspector-tree-deleted".into())
        })
        .id(SharedString::from(format!(
            "inspector-tree-row-{}",
            path.display()
        )))
        .on_drag(DraggedFiles { paths: drag_paths }, |dragged, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| dragged.clone())
        })
        .child(content)
        .into_any_element()
}

pub(super) fn attach_row_end(item: ListItem, end: Option<AnyElement>) -> ListItem {
    match end {
        Some(end) => item.end_slot(end),
        None => item,
    }
}

pub(super) struct RowEnd<'a> {
    pub(super) path: &'a Path,
    pub(super) show_counts: bool,
    pub(super) status: Option<Color>,
    pub(super) counts: (Option<usize>, Option<usize>),
    pub(super) note_count: usize,
    pub(super) inspector: WeakEntity<super::super::Inspector>,
}

pub(super) fn row_end_slot(end: RowEnd<'_>, cx: &App) -> Option<AnyElement> {
    let RowEnd {
        path,
        show_counts,
        status,
        counts,
        note_count,
        inspector,
    } = end;
    let counts = visible_counts(show_counts, counts);
    if counts.is_none() && status.is_none() && note_count == 0 {
        return None;
    }
    let mut end = h_flex().flex_none().items_center().gap(px(6.));
    if note_count > 0 {
        end = end.child(note_count_badge(path, note_count, inspector, cx));
    }
    if let Some((added, removed)) = counts {
        end = end.child(counts_slot(path, added, removed));
    }
    if let Some(color) = status {
        end = end.child(status_slot(path, color));
    }
    Some(end.into_any_element())
}

fn visible_counts(
    show_counts: bool,
    counts: (Option<usize>, Option<usize>),
) -> Option<(usize, usize)> {
    if !show_counts {
        return None;
    }
    match counts {
        (Some(added), Some(removed)) => Some((added, removed)),
        _ => None,
    }
}

fn note_count_badge(
    path: &Path,
    note_count: usize,
    inspector: WeakEntity<super::super::Inspector>,
    cx: &App,
) -> AnyElement {
    let selector = format!("inspector-tree-note-count-{}", file_name(path));
    super::super::note_count::note_count_badge(
        gpui::ElementId::Name(selector.clone().into()),
        selector,
        note_count,
        path.to_path_buf(),
        inspector,
        cx,
    )
}

fn counts_slot(path: &Path, added: usize, removed: usize) -> AnyElement {
    let selector = format!("inspector-tree-counts-{}", file_name(path));
    div()
        .flex_none()
        .debug_selector(move || selector)
        .child(line_counts(added, removed))
        .into_any_element()
}

fn status_slot(path: &Path, color: Color) -> AnyElement {
    let selector = format!("inspector-tree-status-{}", file_name(path));
    div()
        .flex_none()
        .debug_selector(move || selector)
        .child(
            Label::new(status_letter(color))
                .size(LabelSize::Default)
                .color(color),
        )
        .into_any_element()
}

pub(super) fn row_click_handler(
    path: &Path,
    cx: &mut Context<Inspector>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let path = path.to_path_buf();
    cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
        if event.is_right_click() {
            return;
        }
        let __edit = this.file_actions.edit().cloned();
        let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
        click_tree_row(
            this,
            ClickRow {
                rows,
                path: path.clone(),
                modifiers: event.modifiers(),
            },
            window,
            cx,
        );
    })
}

pub(super) fn move_selection(
    this: &mut Inspector,
    cx: &mut Context<Inspector>,
    choose: impl FnOnce(Option<usize>, usize) -> usize,
) {
    let __edit = this.file_actions.edit().cloned();
    let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
    this.file_tree
        .display
        .move_focus(&mut this.file_tree.selection, &rows, choose);
    cx.notify();
}

pub(super) fn open_selection(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    if this.file_actions.is_editing() {
        return;
    }
    let __edit = this.file_actions.edit().cloned();
    let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
    match super::selection::open_kind(
        &super::selection::SelectionParts {
            selection: &mut this.file_tree.selection,
            listings: &mut this.file_tree.listings,
            display: &mut this.file_tree.display,
        },
        &rows,
    ) {
        EntryActivation::ToggleDirectory => {
            if let Some(path) = this.file_tree.selection.focused().map(Path::to_path_buf) {
                toggle_directory(this, path, cx);
            }
        }
        EntryActivation::OpenFile => {
            if let Some(path) = this.file_tree.selection.focused().map(Path::to_path_buf) {
                this.open_file(path, window, cx);
            }
        }
        EntryActivation::Nothing => {}
    }
}

pub(super) fn toggle_directory(this: &mut Inspector, path: PathBuf, cx: &mut Context<Inspector>) {
    if let Some(to_load) = super::selection::toggle_directory(
        &mut super::selection::SelectionParts {
            selection: &mut this.file_tree.selection,
            listings: &mut this.file_tree.listings,
            display: &mut this.file_tree.display,
        },
        &path,
    ) {
        for directory in to_load {
            this.file_tree
                .listings
                .load(this.disk_sync.fs.clone(), directory, cx);
        }
        {
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut this.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &this.changes,
                    edit: this.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
                },
            );
            this.disk_sync.sync_watch(folders, &this.tabs, cx);
        }
        cx.notify();
    } else {
        {
            let folders = crate::inspector::file_tree::folders_to_watch(
                &mut this.file_tree,
                crate::inspector::file_tree::WatchArgs {
                    changes: &this.changes,
                    edit: this.file_actions.edit(),
                    tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
                },
            );
            this.disk_sync.sync_watch(folders, &this.tabs, cx);
        }
        cx.notify();
    }
}

pub(super) fn collapse_selected(
    this: &mut Inspector,
    _window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    if this.file_actions.is_editing() {
        return;
    }
    let __edit = this.file_actions.edit().cloned();
    let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
    match super::selection::collapse(
        &mut super::selection::SelectionParts {
            selection: &mut this.file_tree.selection,
            listings: &mut this.file_tree.listings,
            display: &mut this.file_tree.display,
        },
        &rows,
    ) {
        CollapseOutcome::Collapse => {
            {
                let folders = crate::inspector::file_tree::folders_to_watch(
                    &mut this.file_tree,
                    crate::inspector::file_tree::WatchArgs {
                        changes: &this.changes,
                        edit: this.file_actions.edit(),
                        tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
                    },
                );
                this.disk_sync.sync_watch(folders, &this.tabs, cx);
            }
            cx.notify();
        }
        CollapseOutcome::FocusParent(_) => cx.notify(),
        CollapseOutcome::Nothing => {}
    }
}

pub(super) fn expand_selected(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    if this.file_actions.is_editing() {
        return;
    }
    let __edit = this.file_actions.edit().cloned();
    let rows = this.file_tree.tree_rows(&this.changes, __edit.as_ref());
    match super::selection::expand(
        &mut super::selection::SelectionParts {
            selection: &mut this.file_tree.selection,
            listings: &mut this.file_tree.listings,
            display: &mut this.file_tree.display,
        },
        &rows,
    ) {
        ExpandOutcome::Expand => {
            if let Some(path) = this.file_tree.selection.focused().map(Path::to_path_buf) {
                this.file_tree
                    .listings
                    .load(this.disk_sync.fs.clone(), path, cx);
                {
                    let folders = crate::inspector::file_tree::folders_to_watch(
                        &mut this.file_tree,
                        crate::inspector::file_tree::WatchArgs {
                            changes: &this.changes,
                            edit: this.file_actions.edit(),
                            tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
                        },
                    );
                    this.disk_sync.sync_watch(folders, &this.tabs, cx);
                }
            }
            cx.notify();
        }
        ExpandOutcome::FocusNext => cx.notify(),
        ExpandOutcome::OpenFile => {
            if let Some(path) = this.file_tree.selection.focused().map(Path::to_path_buf) {
                this.open_file(path, window, cx);
            }
        }
        ExpandOutcome::Nothing => {}
    }
}

pub(super) fn collapse_all(this: &mut Inspector, cx: &mut Context<Inspector>) {
    this.file_tree.listings.collapse_all();
    this.file_tree.display.invalidate_rows();
    {
        let folders = crate::inspector::file_tree::folders_to_watch(
            &mut this.file_tree,
            crate::inspector::file_tree::WatchArgs {
                changes: &this.changes,
                edit: this.file_actions.edit(),
                tab_parents: crate::inspector::file_tree::tab_parents(&this.tabs),
            },
        );
        this.disk_sync.sync_watch(folders, &this.tabs, cx);
    }
    cx.notify();
}

pub(super) fn capture_move(
    this: &mut Inspector,
    window: &mut Window,
    cx: &mut Context<Inspector>,
    left: bool,
) {
    if this.file_actions.is_editing() {
        return;
    }
    let (focused, searching) = this.file_tree.filter.focus_state(window, cx);
    if focused && searching {
        return;
    }
    if left {
        collapse_selected(this, window, cx);
    } else {
        expand_selected(this, window, cx);
    }
    cx.stop_propagation();
}

pub(super) fn click_tree_row(
    this: &mut Inspector,
    click: ClickRow,
    window: &mut Window,
    cx: &mut Context<Inspector>,
) {
    if this.file_actions.is_editing() {
        return;
    }
    let path = click.path.clone();
    match super::selection::click(
        &mut super::selection::SelectionParts {
            selection: &mut this.file_tree.selection,
            listings: &mut this.file_tree.listings,
            display: &mut this.file_tree.display,
        },
        click,
    ) {
        ClickOutcome::Marked => {
            window.focus(&this.file_tree.focus_handle, cx);
            cx.notify();
        }
        ClickOutcome::ToggleDirectory => {
            window.focus(&this.file_tree.focus_handle, cx);
            toggle_directory(this, path, cx);
            cx.notify();
        }
        ClickOutcome::OpenFile => {
            window.focus(&this.file_tree.focus_handle, cx);
            this.open_file(path, window, cx);
            cx.notify();
        }
    }
}

pub(super) struct RowFinish<'a> {
    pub(super) path: &'a Path,
    pub(super) appearance: RowAppearance,
    pub(super) is_directory: bool,
}
