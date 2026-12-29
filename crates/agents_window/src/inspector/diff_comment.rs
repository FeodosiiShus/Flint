use std::path::Path;

use editor::{Bias, Editor, display_map::DisplaySnapshot};
use gpui::{AppContext, Context, Entity, Focusable as _, WeakEntity, Window};
use language::{BufferSnapshot, Point};
use ui::{ContextMenu, ContextMenuEntry};

use super::Inspector;
use super::changes_view::{ChangesView, extend_inspector_path_menu};
use crate::thread_view::{attachments::Attachment, relative_path};

pub(super) fn custom_context_menu(
    editor: &mut Editor,
    point: editor::DisplayPoint,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Entity<ContextMenu>> {
    let snapshot = editor.display_snapshot(cx);
    let point = snapshot.display_point_to_point(point, Bias::Right);
    let (buffer, _) = snapshot.buffer_snapshot().point_to_buffer_point(point)?;
    let buffer_id = buffer.remote_id();
    let path = buffer
        .file()
        .and_then(|file| file.as_local())
        .map(|local| local.abs_path(cx))
        .or_else(|| {
            view.read_with(cx, |view, app| view.path_for_buffer(buffer_id, app))
                .ok()
                .flatten()
        })?;
    let (line, has_selection, comment) =
        diff_comment(editor, &snapshot, point, &path, &inspector, cx);
    let focus = editor.focus_handle(cx);
    Some(ContextMenu::build(window, cx, move |menu, _, cx| {
        let menu = menu.context(focus.clone()).action_disabled_when(
            !has_selection,
            "Copy",
            Box::new(editor::actions::Copy),
        );
        let menu = add_to_message_item(menu, comment, inspector.clone());
        extend_inspector_path_menu(menu.separator(), &path, &inspector, true, Some(line), cx)
    }))
}

pub(super) fn diff_comment<C: AppContext>(
    editor: &Editor,
    snapshot: &DisplaySnapshot,
    point: Point,
    path: &Path,
    inspector: &WeakEntity<Inspector>,
    cx: &C,
) -> (u32, bool, Option<String>) {
    let line = snapshot
        .buffer_snapshot()
        .point_to_buffer_point(point)
        .map_or(1, |(_, buffer_point)| buffer_point.row + 1);
    let has_selection = editor.has_non_empty_selection(snapshot);
    let comment = inspector.upgrade().and_then(|inspector| {
        let directory = inspector.read_with(cx, |inspector, _| inspector.directory.clone());
        let (first_line, last_line, text) = if has_selection {
            selected_lines(editor, snapshot).or_else(|| point_line(snapshot, point))?
        } else {
            point_line(snapshot, point)?
        };
        let line_numbers = if first_line == last_line {
            first_line.to_string()
        } else {
            format!("{first_line}-{last_line}")
        };
        let path = relative_path(path, &directory);
        Some(format!("{path}:{line_numbers}\n{text}"))
    });
    (line, has_selection, comment)
}

fn point_line(snapshot: &DisplaySnapshot, point: Point) -> Option<(u32, u32, String)> {
    let (buffer, buffer_point) = snapshot.buffer_snapshot().point_to_buffer_point(point)?;
    let row = buffer_point.row;
    let text = line_text(buffer, row, 0, buffer.line_len(row));
    Some((row + 1, row + 1, text))
}

fn selected_lines(editor: &Editor, snapshot: &DisplaySnapshot) -> Option<(u32, u32, String)> {
    let range = editor.selections.newest::<Point>(snapshot).range();
    let (buffer, range) = snapshot.buffer_snapshot().range_to_buffer_range(range)?;
    let start_row = range.start.row;
    let mut end_row = range.end.row;
    let end_column = if range.end.column == 0 && end_row > start_row {
        end_row -= 1;
        buffer.line_len(end_row)
    } else {
        range.end.column
    };
    let mut lines = Vec::new();
    for row in start_row..=end_row {
        let start = if row == start_row {
            range.start.column
        } else {
            0
        };
        let end = if row == end_row {
            end_column
        } else {
            buffer.line_len(row)
        };
        lines.push(line_text(buffer, row, start, end));
    }
    Some((start_row + 1, end_row + 1, lines.join("\n")))
}

fn line_text(buffer: &BufferSnapshot, row: u32, start: u32, end: u32) -> String {
    if end <= start {
        return String::new();
    }
    buffer
        .text_for_range(Point::new(row, start)..Point::new(row, end))
        .collect()
}

pub(super) fn add_to_message_item(
    menu: ContextMenu,
    comment: Option<String>,
    inspector: WeakEntity<Inspector>,
) -> ContextMenu {
    let Some(comment) = comment else {
        return menu;
    };
    menu.item(
        ContextMenuEntry::new("Add to Message").handler(move |window, cx| {
            let comment = comment.clone();
            inspector
                .update(cx, |inspector, cx| {
                    inspector.add_comment_to_message(comment, window, cx);
                })
                .ok();
        }),
    )
}

impl Inspector {
    pub(super) fn add_comment_to_message(
        &self,
        comment: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(composer) = self
            .file_tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
        else {
            return;
        };
        composer.update(cx, |composer, cx| {
            let draft = composer.composer().read(cx).text(cx);
            let needs_newline = draft
                .chars()
                .next_back()
                .is_some_and(|character| !character.is_whitespace());
            let written = if needs_newline {
                format!("\n{comment}")
            } else {
                comment
            };
            composer.insert_attachments(vec![Attachment::Text(written)], window, cx);
            window.focus(&composer.composer().focus_handle(cx), cx);
        });
    }
}
