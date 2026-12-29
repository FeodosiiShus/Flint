use std::path::{Path, PathBuf};

use editor::{Bias, Editor, display_map::DisplaySnapshot};
use gpui::{App, Context, Entity, Focusable as _, WeakEntity, Window};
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
        diff_comment(editor, &snapshot, point, &view, &inspector, cx);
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

pub(super) fn diff_comment(
    editor: &Editor,
    snapshot: &DisplaySnapshot,
    point: Point,
    view: &WeakEntity<ChangesView>,
    inspector: &WeakEntity<Inspector>,
    cx: &mut Context<Editor>,
) -> (u32, bool, Option<String>) {
    let line = snapshot
        .buffer_snapshot()
        .point_to_buffer_point(point)
        .map_or(1, |(_, buffer_point)| buffer_point.row + 1);
    let has_selection = editor.has_non_empty_selection(snapshot);
    let comment = match inspector.upgrade() {
        Some(inspector) => {
            let directory = inspector.read_with(cx, |inspector, _| inspector.directory.clone());
            let groups = if has_selection {
                selected_groups(editor, snapshot, view, cx)
            } else {
                point_group(snapshot, point, view, cx).into_iter().collect()
            };
            format_groups(groups, &directory)
        }
        None => None,
    };
    (line, has_selection, comment)
}

struct CommentGroup {
    path: PathBuf,
    first_line: u32,
    last_line: u32,
    text: String,
    version: LineVersion,
}

/// Which text the line numbers of a comment count in.
#[derive(PartialEq)]
enum LineVersion {
    New,
    Removed,
    Old,
}

impl LineVersion {
    fn of(
        buffer: &BufferSnapshot,
        is_removed: bool,
        view: &WeakEntity<ChangesView>,
        cx: &App,
    ) -> Self {
        if is_removed {
            return Self::Removed;
        }
        let is_old = view
            .read_with(cx, |view, cx| view.is_old_version(buffer.remote_id(), cx))
            .unwrap_or(false);
        if is_old { Self::Old } else { Self::New }
    }

    fn mark(&self) -> &'static str {
        match self {
            Self::New => "",
            Self::Removed => " (removed)",
            Self::Old => " (old version)",
        }
    }
}

fn point_group(
    snapshot: &DisplaySnapshot,
    point: Point,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> Option<CommentGroup> {
    let multibuffer = snapshot.buffer_snapshot();
    let (buffer, buffer_point) = multibuffer.point_to_buffer_point(point)?;
    let path = buffer_path(buffer, view, cx)?;
    let removed = multibuffer
        .range_to_buffer_ranges_with_deleted_hunks(point..point)
        .any(|(region_buffer, _, deleted_anchor)| {
            region_buffer.remote_id() == buffer.remote_id() && deleted_anchor.is_some()
        });
    let row = buffer_point.row;
    Some(CommentGroup {
        path,
        first_line: row + 1,
        last_line: row + 1,
        text: line_text(buffer, row, 0, buffer.line_len(row)),
        version: LineVersion::of(buffer, removed, view, cx),
    })
}

fn selected_groups(
    editor: &Editor,
    snapshot: &DisplaySnapshot,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> Vec<CommentGroup> {
    let range = editor.selections.newest::<Point>(snapshot).range();
    let regions = snapshot
        .buffer_snapshot()
        .range_to_buffer_ranges_with_deleted_hunks(range)
        .filter_map(|(buffer, range, deleted_anchor)| {
            let start = buffer.offset_to_point(range.start.0);
            let end = buffer.offset_to_point(range.end.0);
            if start == end {
                return None;
            }
            let (first_line, last_line, text) = buffer_lines(buffer, start, end);
            let path = buffer_path(buffer, view, cx)?;
            Some(CommentGroup {
                path,
                first_line,
                last_line,
                text,
                version: LineVersion::of(buffer, deleted_anchor.is_some(), view, cx),
            })
        });
    joined_groups(regions)
}

/// A changed line and the unchanged line after it are regions of their own in the diff, but
/// one piece of the file.
fn joined_groups(regions: impl Iterator<Item = CommentGroup>) -> Vec<CommentGroup> {
    let mut groups: Vec<CommentGroup> = Vec::new();
    for region in regions {
        match groups.last_mut() {
            Some(group)
                if group.path == region.path
                    && group.version == region.version
                    && group.last_line + 1 == region.first_line =>
            {
                group.last_line = region.last_line;
                group.text.push('\n');
                group.text.push_str(&region.text);
            }
            _ => groups.push(region),
        }
    }
    groups
}

fn buffer_lines(buffer: &BufferSnapshot, start: Point, end: Point) -> (u32, u32, String) {
    let start_row = start.row;
    let mut end_row = end.row;
    let end_column = if end.column == 0 && end_row > start_row {
        end_row -= 1;
        buffer.line_len(end_row)
    } else {
        end.column
    };
    let mut lines = Vec::new();
    for row in start_row..=end_row {
        let start_column = if row == start_row { start.column } else { 0 };
        let end_column = if row == end_row {
            end_column
        } else {
            buffer.line_len(row)
        };
        lines.push(line_text(buffer, row, start_column, end_column));
    }
    (start_row + 1, end_row + 1, lines.join("\n"))
}

fn buffer_path(
    buffer: &BufferSnapshot,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> Option<PathBuf> {
    buffer
        .file()
        .and_then(|file| file.as_local())
        .map(|local| local.abs_path(cx))
        .or_else(|| {
            view.read_with(cx, |view, app| {
                view.path_for_buffer(buffer.remote_id(), app)
            })
            .ok()
            .flatten()
        })
}

fn format_groups(groups: Vec<CommentGroup>, directory: &Path) -> Option<String> {
    if groups.is_empty() {
        return None;
    }
    let blocks = groups
        .into_iter()
        .map(|group| {
            let path = relative_path(&group.path, directory);
            let line_numbers = if group.first_line == group.last_line {
                group.first_line.to_string()
            } else {
                format!("{}-{}", group.first_line, group.last_line)
            };
            let mark = group.version.mark();
            format!("{path}:{line_numbers}{mark}\n{}", group.text)
        })
        .collect::<Vec<_>>();
    Some(blocks.join("\n"))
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
