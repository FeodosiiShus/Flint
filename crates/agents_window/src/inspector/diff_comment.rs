use std::path::{Path, PathBuf};

use editor::{Bias, Editor, display_map::DisplaySnapshot};
use gpui::{App, Context, Entity, Focusable as _, WeakEntity, Window, actions};
use language::{BufferSnapshot, Point};
use multi_buffer::Anchor;
use ui::{ContextMenu, ContextMenuEntry};

use util::ResultExt as _;

use super::Inspector;
use super::changes_view::{ChangesView, PathMenuRequest, extend_inspector_path_menu};
use crate::thread_view::{attachments::Attachment, relative_path};

actions!(
    agents_window,
    [
        /// Writes a note at the cursor line of the diff.
        AddDiffNote,
    ]
);

/// The diff view and panel whose context menu this is, and which version.
pub(super) struct DiffMenuTargets {
    pub(super) view: WeakEntity<ChangesView>,
    pub(super) inspector: WeakEntity<Inspector>,
    pub(super) is_new_version: bool,
}

pub(super) fn custom_context_menu(
    editor: &mut Editor,
    point: editor::DisplayPoint,
    targets: DiffMenuTargets,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<Entity<ContextMenu>> {
    let DiffMenuTargets {
        view,
        inspector,
        is_new_version: _is_new_version,
    } = targets;
    let snapshot = editor.display_snapshot(cx);
    let point = snapshot.display_point_to_point(point, Bias::Right);
    let (buffer, _) = snapshot.buffer_snapshot().point_to_buffer_point(point)?;
    let path = buffer_path(buffer, &view, cx)?;
    let directory = inspector
        .upgrade()
        .map(|inspector| inspector.read(cx).session.directory.clone());
    let (line, has_selection, comment) =
        diff_comment(editor, &snapshot, point, &view, directory.as_deref(), cx);
    let anchor_point = if has_selection {
        editor.selections.newest::<Point>(&snapshot).range().end
    } else {
        point
    };
    let (buffer_row, note_line) = anchor_line(&snapshot, anchor_point, has_selection);
    let anchor: Anchor = snapshot
        .buffer_snapshot()
        .anchor_at(anchor_point, Bias::Right);
    let old_version = anchor.diff_base_anchor().is_some()
        || view
            .read_with(cx, |view, app| view.is_old_version(buffer.remote_id(), app))
            .unwrap_or(false);
    let note_buffer_id = Some(buffer.remote_id());
    let editor_entity = cx.entity();
    let focus = editor.focus_handle(cx);
    Some(ContextMenu::build(window, cx, move |menu, _, cx| {
        let menu = menu.context(focus.clone()).action_disabled_when(
            !has_selection,
            "Copy",
            Box::new(editor::actions::Copy),
        );
        let menu = add_to_message_item(menu, comment.clone(), inspector.clone());
        let menu = add_note_item(
            menu,
            comment,
            path.clone(),
            anchor,
            buffer_row,
            note_line.clone(),
            old_version,
            note_buffer_id,
            editor_entity,
            view.clone(),
        );
        extend_inspector_path_menu(
            menu.separator(),
            PathMenuRequest {
                path: &path,
                inspector: &inspector,
                include_copy_path: true,
                row: Some(line),
            },
            cx,
        )
    }))
}

pub(super) fn add_note_at_cursor(
    editor_entity: Entity<Editor>,
    view: WeakEntity<ChangesView>,
    inspector_entity: Option<Entity<Inspector>>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(inspector) = inspector_entity else {
        return;
    };
    let directory = inspector.read(cx).session.directory.clone();
    // The editor is being updated by its own action dispatch: its display
    // map is a separate entity, so snapshot that instead of the editor.
    let display_map = editor_entity.read_with(cx, |editor, _app| editor.display_map.clone());
    let snapshot = display_map.update(cx, move |map, cx| map.snapshot(cx));
    let (comment, path, anchor, buffer_row, note_line, old_version, note_buffer_id) = editor_entity
        .read_with(cx, |editor, cx| {
            let range = editor.selections.newest::<Point>(&snapshot).range();
            let has_selection = editor.has_non_empty_selection(&snapshot);
            let point = if has_selection {
                range.start
            } else {
                // In Split's left column the cursor anchor can be
                // Anchor::Max without ever having been placed; resolve
                // the cursor through its display point instead, which
                // is the line it is drawn on.
                if editor.selections.newest_anchor().head() == Anchor::Max {
                    let display = editor.selections.newest_display(&snapshot).head();
                    snapshot.display_point_to_point(display, Bias::Right)
                } else {
                    editor.selections.newest::<Point>(&snapshot).head()
                }
            };
            let (_, _, comment) =
                diff_comment(editor, &snapshot, point, &view, Some(&directory), cx);
            // The note anchors at the end of a selection, as the menu and
            // the gutter + do; only the comment is written from its start.
            let anchor_point = if has_selection { range.end } else { point };
            // In the left column of Split the cursor's point can sit past
            // the end of its region, where point_to_buffer_point fails;
            // clip it into the multibuffer so the note records its line.
            let found_point = snapshot
                .buffer_snapshot()
                .clip_point(anchor_point, Bias::Right);
            let found = snapshot
                .buffer_snapshot()
                .point_to_buffer_point(found_point);
            let path = found
                .as_ref()
                .and_then(|(buffer, _)| buffer_path(buffer, &view, cx));
            let (buffer_row, note_line) = found.as_ref().map_or_else(
                || (0, String::new()),
                |_| anchor_line(&snapshot, found_point, has_selection),
            );
            let anchor: Anchor = snapshot
                .buffer_snapshot()
                .anchor_at(found_point, Bias::Right);
            let old_version = anchor.diff_base_anchor().is_some()
                || found.as_ref().is_some_and(|(buffer, _)| {
                    view.read_with(cx, |view, app| view.is_old_version(buffer.remote_id(), app))
                        .unwrap_or(false)
                });
            let note_buffer_id = found.as_ref().map(|(buffer, _)| buffer.remote_id());
            (
                comment,
                path,
                anchor,
                buffer_row,
                note_line,
                old_version,
                note_buffer_id,
            )
        });
    let (Some(comment), Some(path)) = (comment, path) else {
        return;
    };
    view.update(cx, |view, cx| {
        view.begin_diff_note(
            comment,
            path,
            anchor,
            buffer_row,
            note_line,
            old_version,
            note_buffer_id,
            &editor_entity,
            window,
            cx,
        );
    })
    .log_err();
}

pub(super) fn diff_comment(
    editor: &Editor,
    snapshot: &DisplaySnapshot,
    point: Point,
    view: &WeakEntity<ChangesView>,
    directory: Option<&Path>,
    cx: &App,
) -> (u32, bool, Option<String>) {
    // A point past the end of its region (the left column of Split after
    // moving down) resolves to nothing; clip it so the line is found.
    let point = snapshot.buffer_snapshot().clip_point(point, Bias::Right);
    let line = snapshot
        .buffer_snapshot()
        .point_to_buffer_point(point)
        .map_or(1, |(_, buffer_point)| buffer_point.row + 1);
    // The selection formats the comment only when this point lies in
    // it; a point elsewhere is noted on its own line.
    let has_selection = editor.has_non_empty_selection(snapshot) && {
        let range = editor.selections.newest::<Point>(snapshot).range();
        range.start <= point && point <= range.end
    };
    let comment = directory.and_then(|directory| {
        let groups = if has_selection {
            selected_groups(editor, snapshot, view, cx)
        } else {
            point_group(snapshot, point, view, cx).into_iter().collect()
        };
        format_groups(groups, directory)
    });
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

pub(super) fn buffer_path_for_header(
    buffer: &BufferSnapshot,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> Option<PathBuf> {
    buffer_path(buffer, view, cx)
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

/// The row and full text of the line holding the note's anchor. The anchor
/// sits at the selection end (`Bias::Right`), so a selection ending at
/// column 0 of a line anchors to the previous line, like `buffer_lines`.
fn anchor_line(
    snapshot: &DisplaySnapshot,
    anchor_point: Point,
    has_selection: bool,
) -> (u32, String) {
    let Some((buffer, buffer_point)) = snapshot
        .buffer_snapshot()
        .point_to_buffer_point(anchor_point)
    else {
        return (0, String::new());
    };
    let mut row = buffer_point.row;
    if has_selection && buffer_point.column == 0 && row > 0 {
        row -= 1;
    }
    (row, line_text(buffer, row, 0, buffer.line_len(row)))
}

fn line_text(buffer: &BufferSnapshot, row: u32, start: u32, end: u32) -> String {
    if end <= start {
        return String::new();
    }
    buffer
        .text_for_range(Point::new(row, start)..Point::new(row, end))
        .collect()
}

fn add_note_item(
    menu: ContextMenu,
    comment: Option<String>,
    path: PathBuf,
    anchor: Anchor,
    buffer_row: u32,
    note_line: String,
    old_version: bool,
    note_buffer_id: Option<language::BufferId>,
    editor: Entity<Editor>,
    view: WeakEntity<ChangesView>,
) -> ContextMenu {
    let Some(comment) = comment else {
        return menu;
    };
    menu.item(
        ContextMenuEntry::new("Add Note").handler(move |window, cx| {
            let formatted = comment.clone();
            let path = path.clone();
            let note_line = note_line.clone();
            view.update(cx, |view, cx| {
                view.begin_diff_note(
                    formatted,
                    path,
                    anchor,
                    buffer_row,
                    note_line,
                    old_version,
                    note_buffer_id,
                    &editor,
                    window,
                    cx,
                );
            })
            .log_err();
        }),
    )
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
            .files
            .tree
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

    pub(super) fn send_diff_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes_count = {
            let view = self.folder.view.read(cx);
            let saved = view
                .diff_notes
                .notes
                .iter()
                .filter(|note| note.editor.is_none())
                .count();
            let editing_has_text = view.diff_notes.notes.iter().any(|note| {
                note.editor
                    .as_ref()
                    .is_some_and(|editor| !editor.read(cx).text(cx).trim().is_empty())
            });
            saved + usize::from(editing_has_text)
        };
        if notes_count == 0 {
            return;
        }
        let Some(composer) = self
            .files
            .tree
            .composer
            .as_ref()
            .and_then(|composer| composer.upgrade())
        else {
            self.session.thread.update(cx, |thread, _cx| {
                thread.push_notice(
                    "The notes were not sent: the message field is not available.",
                    true,
                );
            });
            return;
        };
        if !composer.read(cx).can_send(cx) {
            self.session.thread.update(cx, |thread, _cx| {
                thread.push_notice(
                    "The notes were not sent: this session cannot take a message now.",
                    true,
                );
            });
            return;
        }
        // `take_diff_notes_for_send` must remove the note blocks from the diff
        // before it drains them, so a sent note cannot linger or be sent twice.
        let notes = self
            .folder
            .view
            .update(cx, |view, cx| view.take_diff_notes_for_send(cx));
        if notes.is_empty() {
            return;
        }
        let message = notes
            .iter()
            .map(|(formatted, text)| format!("{formatted}\n{text}"))
            .collect::<Vec<_>>()
            .join("\n\n");
        // One message after the running turn (or at once when idle), through
        // the thread's own send path; the draft in the field is not touched.
        self.session
            .thread
            .update(cx, |thread, cx| thread.send_after_turn(message, cx));
        self.folder.view.update(cx, |view, cx| {
            view.focus_diff_editor(window, cx);
        });
        cx.notify();
    }
}
