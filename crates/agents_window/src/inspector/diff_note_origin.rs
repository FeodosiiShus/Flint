use std::path::PathBuf;

use editor::{
    Bias, DisplayPoint, Editor,
    display_map::{DisplayRow, DisplaySnapshot},
};
use gpui::{App, Context, Entity, WeakEntity, Window};
use language::Point;
use multi_buffer::Anchor;
use ui::prelude::*;
use util::ResultExt as _;

use super::Inspector;
use super::changes_view::ChangesView;
use super::diff_comment::diff_comment;

pub(super) struct DiffNoteOrigin {
    pub(super) formatted: String,
    pub(super) path: PathBuf,
    pub(super) anchor: Anchor,
    pub(super) buffer_row: u32,
    pub(super) note_line: String,
    pub(super) old_version: bool,
    pub(super) note_buffer_id: Option<language::BufferId>,
}

/// The place and text a note at `point` of the diff would be sent with, or
/// `None` when the line under that point has no file. The editor's own
/// selection is respected: a selection that covers the point makes the
/// note for the selection.
pub(super) fn diff_note_origin(
    editor: &Editor,
    snapshot: &DisplaySnapshot,
    anchor_point: Point,
    directory: &std::path::Path,
    view: &WeakEntity<ChangesView>,
    cx: &App,
) -> Option<DiffNoteOrigin> {
    let has_selection = editor.has_non_empty_selection(snapshot);
    let comment_point = anchor_point;
    let (_, _, comment) = diff_comment(editor, snapshot, comment_point, view, Some(directory), cx);
    let anchor_point = if has_selection {
        editor.selections.newest::<Point>(snapshot).range().end
    } else {
        anchor_point
    };
    let multibuffer = snapshot.buffer_snapshot();
    let (buffer, _) = multibuffer.point_to_buffer_point(anchor_point)?;
    let path = view
        .read_with(cx, |view, app| {
            view.path_for_buffer(buffer.remote_id(), app)
        })
        .ok()
        .flatten()?;
    let formatted = comment?;
    let anchor: Anchor = multibuffer.anchor_at(anchor_point, Bias::Right);
    let (buffer_row, note_line) = anchor_line_at(snapshot, anchor_point, has_selection);
    let old_version = anchor.diff_base_anchor().is_some()
        || view
            .read_with(cx, |view, app| view.is_old_version(buffer.remote_id(), app))
            .unwrap_or(false);
    Some(DiffNoteOrigin {
        formatted,
        path,
        anchor,
        buffer_row,
        note_line,
        old_version,
        note_buffer_id: Some(buffer.remote_id()),
    })
}

/// The row and full text of the line holding the note's anchor, like
/// `diff_comment::anchor_line`: a selection ending at column 0 anchors to
/// the previous line.
fn anchor_line_at(snapshot: &DisplaySnapshot, point: Point, has_selection: bool) -> (u32, String) {
    let multibuffer = snapshot.buffer_snapshot();
    let Some((buffer, buffer_point)) = multibuffer.point_to_buffer_point(point) else {
        return (0, String::new());
    };
    let mut row = buffer_point.row;
    if has_selection && buffer_point.column == 0 && row > 0 {
        row -= 1;
    }
    let text: String = buffer
        .text_for_range(Point::new(row, 0)..Point::new(row, buffer.line_len(row)))
        .collect();
    (row, text)
}

/// The `+` button in the gutter of a diff line. A click opens the note field
/// below that line, exactly as Add Note does.
pub(super) fn gutter_note_button(
    editor: &Editor,
    row: DisplayRow,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    _editor_entity: Entity<Editor>,
    _window: &mut Window,
    cx: &mut Context<Editor>,
) -> Option<IconButton> {
    let snapshot = editor.display_snapshot(cx);
    let point = snapshot.display_point_to_point(DisplayPoint::new(row, 0), Bias::Right);
    let directory = inspector
        .upgrade()
        .map(|inspector| inspector.read(cx).directory.clone())?;
    diff_note_origin(editor, &snapshot, point, &directory, &view, cx)?;
    Some(
        IconButton::new(("inspector-diff-note-plus", row.0 as usize), IconName::Plus)
            .icon_size(IconSize::XSmall)
            .size(ButtonSize::None)
            .icon_color(Color::Placeholder)
            .style(ButtonStyle::Transparent),
    )
}

/// Runs when the mouse comes up on the `+`: opens the note field for the
/// line under the mouse (or the selection covering it).
pub(super) fn gutter_note_clicked(
    editor: &mut Editor,
    row: DisplayRow,
    view: WeakEntity<ChangesView>,
    inspector: WeakEntity<Inspector>,
    editor_entity: Entity<Editor>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) {
    let snapshot = editor.display_snapshot(cx);
    let point = snapshot.display_point_to_point(DisplayPoint::new(row, 0), Bias::Right);
    let Some(directory) = inspector
        .upgrade()
        .map(|inspector| inspector.read(cx).directory.clone())
    else {
        return;
    };
    let Some(origin) = diff_note_origin(editor, &snapshot, point, &directory, &view, cx) else {
        return;
    };
    view.update(cx, |view, cx| {
        view.begin_diff_note(
            origin.formatted,
            origin.path,
            origin.anchor,
            origin.buffer_row,
            origin.note_line,
            origin.old_version,
            origin.note_buffer_id,
            &editor_entity,
            window,
            cx,
        );
    })
    .log_err();
}
