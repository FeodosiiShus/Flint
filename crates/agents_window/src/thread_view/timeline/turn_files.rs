//! The card below a finished answer: the files that turn changed, worked out
//! once when the turn ended. Rows are folded at first; unfolding one draws its
//! diff in the conversation. The row itself folds and unfolds; its name is a
//! control of its own that opens the file. The card is not kept when the
//! session is opened again.

use std::sync::Arc;

use gpui::{AnyElement, Context, MouseButton, Role, SharedString, Window};
use ui::{DiffStat, keyboard_focus_ring, prelude::*};

use super::{EntryKey, Timeline, TimelineEvent};
use crate::thread_view::{
    code_blocks::{PreparedDiff, render_diff_card},
    format::{KnownCounts, change_name, changed_files_label, total_counts_if_known},
};
use crate::{
    inspector::file_icon,
    thread::{ComputedDiff, DiffLine},
};

/// Prepared diffs of unfolded card rows, keyed by row and holding the
/// row's lines Arc itself, so a replaced card never serves the old diff.
pub(super) type TurnFileDiffs = std::cell::RefCell<
    std::collections::HashMap<EntryKey, (Arc<[DiffLine]>, std::rc::Rc<PreparedDiff>)>,
>;

impl Timeline {
    /// The focus handles of the card rows while they are drawn, for tests
    /// that check where the keyboard stands after Tabbing, never to move it.
    #[cfg(test)]
    pub(crate) fn turn_file_focuses(&self) -> Vec<(gpui::FocusHandle, gpui::FocusHandle)> {
        self.turn_file_focus.borrow().values().cloned().collect()
    }

    #[cfg(test)]
    pub(crate) fn keys_len_for_test(&self) -> usize {
        self.keys.len()
    }

    /// The card of the turn that ends at `end`, below its answer.
    pub(super) fn render_turn_files_card(
        &self,
        end: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let files = thread.turn_files(end);
        if files.is_empty() {
            return None;
        }
        let directory = thread.working_directory().to_path_buf();
        let totals = total_counts_if_known(files);
        let (prompt, ordinal, prompt_index) = prompt_of(thread.shown_entries(), end)?;
        let burst = thread.turn_file_ordinal(prompt_index, end);
        let mut rows = Vec::new();
        for (index, file) in files.iter().enumerate() {
            let key = EntryKey::TurnFile {
                prompt: prompt.clone(),
                ordinal,
                ordinal_of_burst: burst,
                path: file.file.path.clone(),
            };
            let is_open = self.is_expanded(&key, false);
            rows.push(
                self.render_turn_file_row(file, index, end, &key, is_open, &directory, window, cx),
            );
        }
        let mut header = h_flex()
            .id(("turn-files-header", end))
            .debug_selector(|| "turn-files-header".into())
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .child(
                Label::new(changed_files_label(
                    files.len(),
                    "changed file",
                    "changed files",
                ))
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

    /// Remeasures the row a card hangs on after it folds or unfolds: the
    /// last entry of its turn, found by the prompt key. When that prompt
    /// cannot be found, remeasures nothing rather than the wrong row.
    pub(super) fn toggle_turn_file_row(
        &mut self,
        key: &EntryKey,
        is_open: bool,
        cx: &mut Context<Self>,
    ) {
        let prompt_key = key.prompt_key();
        let count = self.thread.read(cx).shown_entries().len();
        let rendered = prompt_key
            .and_then(|prompt_key| {
                self.keys
                    .iter()
                    .position(|row| row.as_ref() == Some(&prompt_key))
            })
            .map(|prompt_row| {
                // The last entry of the turn: the prompt row itself, or
                // the entry before the next user entry.
                let next_user = (prompt_row + 1..count).find(|index| {
                    matches!(
                        self.thread.read(cx).shown_entries().get(*index),
                        Some(crate::thread::ThreadEntry::User { .. })
                    )
                });
                next_user.map_or(count.saturating_sub(1), |next| next - 1)
            });
        if let Some(rendered) = rendered {
            if !is_open {
                self.list.pause_following_tail();
            }
            self.list.remeasure_items(rendered..rendered + 1);
        }
    }

    fn render_turn_file_row(
        &self,
        file: &ComputedDiff,
        index: usize,
        end: usize,
        key: &EntryKey,
        is_open: bool,
        directory: &std::path::Path,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let name = change_name(&file.file.path, file.renamed_from.as_deref(), directory);
        let folder = parent_name(&file.file.path, directory);
        let counts = KnownCounts::of(file);
        let label = row_label(&name, counts, file.renamed_from.is_some());
        let chevron = if is_open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let path = file.file.path.clone();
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
            .track_focus(&row_focus)
            .tab_index(0)
            .role(Role::DisclosureTriangle)
            .aria_label(label)
            .aria_expanded(is_open)
            .focus_visible(|style| style.shadow(vec![keyboard_focus_ring(colors.border_focused)]))
            .w_full()
            .min_w_0()
            .h(px(28.))
            .gap(px(6.))
            .items_center()
            .cursor_pointer()
            .text_color(colors.text_muted)
            .hover(|style| style.text_color(colors.text))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle(&toggle_key, is_open, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .child(Icon::new(chevron).size(IconSize::Small).color(Color::Muted)),
            )
            .child(div().flex_none().child(file_icon(&file.file.path, cx)))
            .child(
                // The name is a control of its own: it opens the file.
                div()
                    .id(SharedString::from(format!("turn-files-name-{end}-{index}")))
                    .debug_selector(move || format!("turn-files-name-{index}"))
                    .track_focus(&name_focus)
                    .tab_index(0)
                    .role(Role::Link)
                    .aria_label(SharedString::from(name.clone()))
                    .focus_visible(|style| {
                        style.shadow(vec![keyboard_focus_ring(colors.border_focused)])
                    })
                    .min_w_0()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(TimelineEvent::OpenFile(path.clone()));
                    }))
                    .child(Label::new(name).size(LabelSize::Default).truncate()),
            );
        if let Some(folder) = folder {
            row = row.child(
                Label::new(folder)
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
        if !is_open {
            return row.into_any_element();
        }
        // Keep the lines Arc itself in the entry and compare by identity:
        // while both Arcs are alive they cannot alias, so a replaced card
        // under the same key never serves the old delivery's diff.
        let diff = {
            let mut cache = self.turn_file_diffs.borrow_mut();
            match cache.get(key) {
                Some((cached_lines, cached)) if Arc::ptr_eq(cached_lines, &file.lines) => {
                    cached.clone()
                }
                _ => {
                    let prepared =
                        PreparedDiff::with_file(file.lines.clone(), file.file.clone(), file.place);
                    cache.insert(key.clone(), (file.lines.clone(), prepared.clone()));
                    prepared
                }
            }
        };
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
}

/// What a screen reader reads for a row: the file, what happened to it and
/// its numbers. The lines of the diff are read by unfolding the row.
fn row_label(name: &str, counts: KnownCounts, renamed: bool) -> SharedString {
    let mut label = name.to_string();
    if let Some((added, removed)) = counts.lines() {
        if renamed && added == 0 && removed == 0 {
            label.push_str(", renamed");
        } else {
            label.push_str(&format!(", +{added} −{removed}"));
        }
    }
    label.into()
}

fn parent_name(path: &std::path::Path, directory: &std::path::Path) -> Option<String> {
    let relative = path.strip_prefix(directory).unwrap_or(path);
    relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
}

/// The prompt that began the turn ending at `end` (its index, bounded by
/// `end` as here, so a later turn sending the same text cannot be taken
/// for it), with how often its text was sent before it: the identity a
/// card row is keyed by, as a user entry is, so it survives the entries
/// around it moving.
fn prompt_of(
    entries: &[crate::thread::ThreadEntry],
    end: usize,
) -> Option<(SharedString, usize, usize)> {
    let mut last_user: Option<(usize, SharedString)> = None;
    for (index, entry) in entries.iter().enumerate().take(end + 1) {
        if let crate::thread::ThreadEntry::User { text } = entry {
            last_user = Some((index, text.clone()));
        }
    }
    let (prompt_index, text) = last_user?;
    let ordinal = entries
        .iter()
        .take(prompt_index)
        .filter(|entry| {
            matches!(entry, crate::thread::ThreadEntry::User { text: other } if other == &text)
        })
        .count();
    Some((text, ordinal, prompt_index))
}
