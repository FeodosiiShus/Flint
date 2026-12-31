//! The card below a finished answer: the files that turn changed, worked out
//! once when the turn ended. Rows are folded at first; unfolding one draws its
//! diff in the conversation. The row itself folds and unfolds; its name is a
//! control of its own that opens the file. The card is not kept when the
//! session is opened again.

use gpui::{AnyElement, Context, MouseButton, Role, SharedString, Window};
use ui::{DiffStat, keyboard_focus_ring, prelude::*};

use super::{EntryKey, Timeline, TimelineEvent};
use crate::thread_view::{
    code_blocks::{PreparedDiff, render_diff_card},
    format::{KnownCounts, change_name, total_counts_if_known},
};
use crate::{inspector::file_icon, thread::ComputedDiff};

impl Timeline {
    /// The focus handles of the card rows, for tests that put the keyboard on a row.
    #[cfg(test)]
    pub(crate) fn turn_file_focuses(&self) -> Vec<(gpui::FocusHandle, gpui::FocusHandle)> {
        self.turn_file_focus.borrow().values().cloned().collect()
    }

    /// The card of the turn that ends at `turn_end`, below its answer. `end`
    /// names the row it hangs on, for the selectors.
    pub(super) fn render_turn_files_card(
        &self,
        turn_end: usize,
        end: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let files = thread.turn_files(turn_end);
        if files.is_empty() {
            return None;
        }
        let directory = thread.working_directory().to_path_buf();
        let totals = total_counts_if_known(files);
        let mut rows = Vec::new();
        for (index, file) in files.iter().enumerate() {
            let key = EntryKey::TurnFile {
                turn_end: turn_end as u64,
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
        directory: &std::path::Path,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let name = change_name(&file.file.path, file.renamed_from.as_deref(), directory);
        let folder = parent_name(&file.file.path, directory);
        let counts = KnownCounts::of(file);
        let label = row_label(&name, counts);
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
            .or_insert_with(|| (cx.focus_handle(), cx.focus_handle()))
            .clone();
        let toggle_key = key.clone();
        let open_path = path.clone();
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
            .on_key_down(cx.listener({
                let key = key.clone();
                move |this, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                        cx.stop_propagation();
                        this.toggle(&key, is_open, cx);
                    }
                }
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
                        cx.emit(TimelineEvent::OpenFile(open_path.clone()));
                    }))
                    .on_key_down(cx.listener({
                        let path = path.clone();
                        move |_, event: &gpui::KeyDownEvent, _, cx| {
                            if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                                cx.stop_propagation();
                                cx.emit(TimelineEvent::OpenFile(path.clone()));
                            }
                        }
                    }))
                    .child(Label::new(name.clone()).size(LabelSize::Default).truncate()),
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
        let diff = PreparedDiff::with_file(file.lines.clone(), file.file.clone(), file.place);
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

/// The card says only what is known: how many files changed in the turn.
fn changed_files_label(count: usize) -> String {
    if count == 1 {
        "1 changed file".to_string()
    } else {
        format!("{count} changed files")
    }
}

/// What a screen reader reads for a row: the file, what happened to it and
/// its numbers. The lines of the diff are read by unfolding the row.
fn row_label(name: &str, counts: KnownCounts) -> SharedString {
    let mut label = name.to_string();
    if let Some((added, removed)) = counts.lines() {
        if added == 0 && removed == 0 {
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
