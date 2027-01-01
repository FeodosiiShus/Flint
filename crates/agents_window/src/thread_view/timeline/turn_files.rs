//! The card below a finished answer: the files that turn changed, worked out
//! once when the turn ended. Rows are folded at first; unfolding one draws its
//! diff in the conversation, from the texts the turn left behind. The row itself
//! folds and unfolds; its name is a control of its own that opens the file. The
//! card is not kept when the session is opened again.

use std::{collections::HashMap, path::Path, rc::Rc, sync::Arc};

use gpui::{AnyElement, Context, FocusHandle, MouseButton, Role, SharedString, Window};
use ui::{DiffStat, Tooltip, keyboard_focus_ring, prelude::*};
use util::paths::PathWithPosition;

use super::{EntryKey, Timeline};
use crate::{
    inspector::file_icon,
    thread::{ComputedDiff, DiffLine},
    thread_view::{
        code_blocks::{PreparedDiff, render_diff_card},
        format::{KnownCounts, change_name, total_counts_if_known},
        links,
    },
};

/// Prepared diffs of unfolded card rows, keyed by row and holding the row's
/// lines identity, so a replaced card never serves the old diff.
pub(super) type TurnFileDiffs =
    std::cell::RefCell<HashMap<EntryKey, (Arc<[DiffLine]>, Rc<PreparedDiff>)>>;

impl Timeline {
    /// The focus handles of the card rows while they are drawn, for tests
    /// that check where the keyboard stands after Tabbing.
    #[cfg(test)]
    pub(crate) fn turn_file_focuses(&self) -> Vec<(FocusHandle, FocusHandle)> {
        self.turn_file_focus.borrow().values().cloned().collect()
    }

    #[cfg(test)]
    pub(crate) fn keys_len_for_test(&self) -> usize {
        self.keys.len()
    }

    #[cfg(test)]
    pub(crate) fn scroll_to_row_for_test(&mut self, row: usize, cx: &mut Context<Self>) {
        self.scroll_to_row(row, cx);
    }

    /// Forgets the prepared diffs and focus handles of card rows whose
    /// entry is no longer shown.
    pub(super) fn forget_turn_files(&self, is_present: &impl Fn(&EntryKey) -> bool) {
        self.turn_file_diffs
            .borrow_mut()
            .retain(|key, _| is_present(key));
        self.turn_file_focus
            .borrow_mut()
            .retain(|key, _| is_present(key));
    }

    /// Whether the card row of the entry stamped `stamp` was found and its
    /// row remeasured after folding or unfolding it.
    pub(super) fn toggle_turn_file(
        &mut self,
        stamp: u64,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let thread = self.thread.read(cx);
        let row = (0..thread.shown_entries().len())
            .find(|index| thread.shown_turn_stamp(*index) == Some(stamp));
        if let Some(row) = row {
            if !is_open {
                self.list.pause_following_tail();
            }
            self.list.remeasure_items(row..row + 1);
            true
        } else {
            false
        }
    }

    /// The card of the turn that ends at `end`, below its answer.
    pub(super) fn render_turn_files_card(
        &self,
        end: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (folder, files) = thread.turn_files(end);
        if files.is_empty() {
            return None;
        }
        let stamp = thread.shown_turn_stamp(end)?;
        // Relativise against the folder the turn was worked out in, not
        // the one the agent happens to be in now.
        let directory = folder.unwrap_or_else(|| thread.working_directory().to_path_buf());
        let totals = total_counts_if_known(files);
        let mut header = h_flex()
            .id(("turn-files-header", end))
            .debug_selector(|| "turn-files-header".into())
            .w_full()
            .min_w_0()
            .mt(px(8.))
            .gap(px(8.))
            .items_center()
            .child(
                Label::new(changed_files_label(files.len()))
                    .size(LabelSize::Default)
                    .color(Color::Muted)
                    .truncate(),
            );
        if let Some((added, removed)) = totals {
            header = header.child(
                DiffStat::new(("turn-files-totals", end), added, removed)
                    .label_size(LabelSize::Default),
            );
        }
        let mut rows = Vec::with_capacity(files.len());
        for (index, file) in files.iter().enumerate() {
            let key = EntryKey::TurnFile {
                stamp,
                path: file.file.path.clone(),
            };
            let is_open = self.is_expanded(&key, false);
            rows.push(
                self.render_turn_file_row(file, index, end, &key, is_open, &directory, window, cx),
            );
        }
        Some(
            v_flex()
                .id(("turn-files-card", end))
                .debug_selector(|| "turn-files-card".into())
                .w_full()
                .min_w_0()
                .gap(px(4.))
                .child(header)
                .children(rows)
                .into_any_element(),
        )
    }

    fn render_turn_file_row(
        &self,
        file: &ComputedDiff,
        index: usize,
        end: usize,
        key: &EntryKey,
        is_open: bool,
        directory: &Path,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let name = change_name(&file.file.path, file.renamed_from.as_deref(), directory);
        let folder = parent_name(&file.file.path, directory);
        let counts = KnownCounts::of(file);
        let deleted = file.deleted;
        let added_file = file.file.old_text.is_none() && file.renamed_from.is_none();
        let status = if file.renamed_from.is_some() {
            Some("Renamed")
        } else if deleted {
            Some("Deleted")
        } else if added_file {
            Some("Added")
        } else {
            None
        };
        let note = match file.lines.as_ref() {
            [DiffLine::Hunk(text)] => Some(text.clone()),
            _ => None,
        };
        let expandable = note.is_none();
        let chevron = if is_open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let (row_focus, name_focus) = self
            .turn_file_focus
            .borrow_mut()
            .entry(key.clone())
            .or_insert_with(|| {
                (
                    cx.focus_handle().tab_stop(true),
                    cx.focus_handle().tab_stop(true),
                )
            })
            .clone();
        let toggle_key = key.clone();
        let mut row = h_flex()
            .id(SharedString::from(format!("turn-files-row-{end}-{index}")))
            .debug_selector(move || format!("turn-files-row-{index}"))
            .w_full()
            .min_w_0()
            .h(px(28.))
            .gap(px(6.))
            .items_center()
            .aria_label(row_label(&name, counts, status, note.as_deref()));
        if expandable {
            row = row
                .track_focus(&row_focus)
                .tab_index(0)
                .role(Role::DisclosureTriangle)
                .aria_expanded(is_open)
                .focus_visible(|style| {
                    style.shadow(vec![keyboard_focus_ring(colors.border_focused)])
                })
                .cursor_pointer()
                .text_color(colors.text_muted)
                .hover(|style| style.text_color(colors.text))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle(&toggle_key, is_open, cx);
                }));
        }
        row = if expandable {
            row.child(
                div()
                    .flex_none()
                    .child(Icon::new(chevron).size(IconSize::Small).color(Color::Muted)),
            )
        } else {
            row.child(div().flex_none().w(IconSize::Small.rems()).h(px(1.)))
        }
        .child(div().flex_none().child(file_icon(&file.file.path, cx)));
        let path = file.file.path.clone();
        let project = directory.to_path_buf();
        row = row.child(self.turn_file_name(
            file,
            index,
            end,
            name,
            deleted,
            &name_focus,
            path,
            project,
            colors.border_focused,
            cx,
        ));
        if let Some(folder) = folder {
            row = row.child(
                Label::new(folder)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            );
        }
        if let Some(status) = status {
            row = row.child(
                Label::new(status)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            );
        }
        if let Some((added, removed)) = counts.lines() {
            row = row.child(
                DiffStat::new(
                    SharedString::from(format!("turn-file-counts-{end}-{index}")),
                    added,
                    removed,
                )
                .label_size(LabelSize::Default),
            );
        }
        if let Some(note) = &note {
            row = row.child(
                Label::new(note.clone())
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            );
        }
        if !is_open || !expandable {
            return row.into_any_element();
        }
        let diff = self.prepared_turn_diff(key, file);
        let id = SharedString::from(format!("turn-files-diff-{end}-{index}"));
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(4.))
            .child(row)
            .child(
                div()
                    .pl(px(16.))
                    .child(render_diff_card(id, &diff, window, cx)),
            )
            .into_any_element()
    }

    fn turn_file_name(
        &self,
        file: &ComputedDiff,
        index: usize,
        end: usize,
        name: String,
        deleted: bool,
        name_focus: &FocusHandle,
        path: std::path::PathBuf,
        project: std::path::PathBuf,
        border_focused: gpui::Hsla,
        cx: &Context<Self>,
    ) -> AnyElement {
        if deleted {
            return div()
                .id(SharedString::from(format!("turn-files-name-{end}-{index}")))
                .debug_selector(move || format!("turn-files-name-{index}"))
                .min_w_0()
                .child(
                    Label::new(name)
                        .size(LabelSize::Default)
                        .color(Color::Muted)
                        .strikethrough()
                        .truncate(),
                )
                .into_any_element();
        }
        let base = div()
            .id(SharedString::from(format!("turn-files-name-{end}-{index}")))
            .debug_selector(move || format!("turn-files-name-{index}"))
            .track_focus(name_focus)
            .tab_index(0)
            .role(Role::Link)
            .aria_label(SharedString::from(name.clone()))
            .focus_visible(move |style| style.shadow(vec![keyboard_focus_ring(border_focused)]))
            .min_w_0();
        let file_at = PathWithPosition {
            path,
            row: file.reported_line().or_else(|| first_changed_row(file)),
            column: None,
        };
        base.cursor_pointer()
            .hover(|style| style.underline())
            .tooltip(Tooltip::text("Open File"))
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
            })
            .on_click(cx.listener(move |_this, _event, window, cx| {
                cx.stop_propagation();
                links::open_file(file_at.clone(), Some(project.clone()), window, cx);
            }))
            .child(Label::new(name).size(LabelSize::Default).truncate())
            .into_any_element()
    }

    fn prepared_turn_diff(&self, key: &EntryKey, file: &ComputedDiff) -> Rc<PreparedDiff> {
        let mut cache = self.turn_file_diffs.borrow_mut();
        use std::collections::hash_map::Entry;
        match cache.entry(key.clone()) {
            Entry::Occupied(slot) if Arc::ptr_eq(&slot.get().0, &file.lines) => {
                slot.get().1.clone()
            }
            Entry::Occupied(mut slot) => {
                let prepared =
                    PreparedDiff::with_file(file.lines.clone(), file.file.clone(), file.place);
                slot.insert((file.lines.clone(), prepared.clone()));
                prepared
            }
            Entry::Vacant(slot) => {
                let prepared =
                    PreparedDiff::with_file(file.lines.clone(), file.file.clone(), file.place);
                slot.insert((file.lines.clone(), prepared.clone()));
                prepared
            }
        }
    }
}

fn changed_files_label(count: usize) -> String {
    if count == 1 {
        "1 changed file".to_string()
    } else {
        format!("{count} changed files")
    }
}

/// What a screen reader reads for a row: the file, what happened to it and
/// its numbers. The lines of the diff are read by unfolding the row.
fn row_label(
    name: &str,
    counts: KnownCounts,
    status: Option<&str>,
    note: Option<&str>,
) -> SharedString {
    let mut label = name.to_string();
    if let Some(status) = status {
        label.push_str(", ");
        label.push_str(status);
    }
    if let Some((added, removed)) = counts.lines() {
        label.push_str(&format!(", +{added} −{removed}"));
    }
    if let Some(text) = note {
        label.push_str(", ");
        label.push_str(text);
    }
    label.into()
}

/// The new-side line of the first changed line in the diff, counted from
/// 1, plus the lines before the diff's first hunk: where a click on the
/// name lands, as a link to a file in a step lands at the line the agent
/// worked on.
fn first_changed_row(file: &ComputedDiff) -> Option<u32> {
    let place = file.place?;
    let mut new_line = place.lines_before as u32;
    for line in file.lines.iter() {
        match line {
            DiffLine::Hunk(header) => {
                if let Some(start) = header
                    .split_once(" +")
                    .and_then(|(_, rest)| rest.split([',', ' ']).next())
                    .and_then(|start| start.parse::<u32>().ok())
                {
                    new_line = start.saturating_sub(1);
                }
            }
            DiffLine::Context(_) => new_line += 1,
            DiffLine::Added(_) => return Some(new_line + 1),
            DiffLine::Removed(_) => {}
        }
    }
    None
}

fn parent_name(path: &Path, directory: &Path) -> Option<String> {
    let relative = path.strip_prefix(directory).unwrap_or(path);
    relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
}
