//! The card below a finished answer: the files that turn changed, worked out
//! once when the turn ended. It is not kept when the session is opened again.

use gpui::{AnyElement, Context};
use ui::{DiffStat, Tooltip, prelude::*};
use util::paths::PathWithPosition;

use super::Timeline;
use crate::{
    inspector::file_icon,
    thread::{ComputedDiff, DiffLine},
    thread_view::{
        format::{KnownCounts, change_name, total_counts_if_known},
        links,
    },
};

impl Timeline {
    /// The card of the turn that ends at `end`, below its answer.
    pub(super) fn render_turn_files_card(
        &self,
        end: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let (folder, files) = thread.turn_files(end);
        if files.is_empty() {
            return None;
        }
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
            rows.push(self.render_turn_file_row(file, index, end, &directory, cx));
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
}

fn changed_files_label(count: usize) -> String {
    if count == 1 {
        "1 changed file".to_string()
    } else {
        format!("{count} changed files")
    }
}

impl Timeline {
    fn render_turn_file_row(
        &self,
        file: &ComputedDiff,
        index: usize,
        end: usize,
        directory: &std::path::Path,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = change_name(&file.file.path, file.renamed_from.as_deref(), directory);
        let folder = parent_name(&file.file.path, directory);
        let counts = KnownCounts::of(file);
        let deleted = file.deleted;
        let added = file.file.old_text.is_none() && file.renamed_from.is_none();
        let status = if file.renamed_from.is_some() {
            Some("Renamed")
        } else if deleted {
            Some("Deleted")
        } else if added {
            Some("Added")
        } else {
            None
        };
        let path = file.file.path.clone();
        let project = directory.to_path_buf();
        let note = match file.lines.as_ref() {
            [DiffLine::Hunk(text)] => Some(text.clone()),
            _ => None,
        };
        let mut row = h_flex()
            .id(SharedString::from(format!("turn-files-row-{end}-{index}")))
            .debug_selector(move || format!("turn-files-row-{index}"))
            .w_full()
            .min_w_0()
            .h(px(28.))
            .gap(px(8.))
            .items_center()
            .child(div().flex_none().child(file_icon(&file.file.path, cx)));
        if deleted {
            row = row.child(
                div()
                    .id(SharedString::from(format!("turn-files-name-{end}-{index}")))
                    .debug_selector(move || format!("turn-files-name-{index}"))
                    .min_w_0()
                    .child(
                        Label::new(name)
                            .size(LabelSize::Default)
                            .color(Color::Muted)
                            .strikethrough()
                            .truncate(),
                    ),
            );
        } else {
            let file_at = PathWithPosition {
                path,
                row: file.reported_line().or_else(|| first_changed_row(file)),
                column: None,
            };
            row = row.child(
                div()
                    .id(SharedString::from(format!("turn-files-name-{end}-{index}")))
                    .debug_selector(move || format!("turn-files-name-{index}"))
                    .min_w_0()
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .tooltip(Tooltip::text("Open File"))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        links::open_file(file_at.clone(), Some(project.clone()), window, cx);
                    })
                    .child(Label::new(name).size(LabelSize::Default).truncate()),
            );
        }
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
        if let Some(note) = note {
            row = row.child(
                Label::new(note)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .truncate(),
            );
        }
        row.into_any_element()
    }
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

fn parent_name(path: &std::path::Path, directory: &std::path::Path) -> Option<String> {
    let relative = path.strip_prefix(directory).unwrap_or(path);
    relative
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
}
