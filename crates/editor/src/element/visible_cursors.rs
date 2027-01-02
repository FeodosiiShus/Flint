use super::selection_edges::cursor_shape_supports_cursor_animation;
use super::{CursorLayout, CursorName, EditorElement, LineWithInvisibles, SelectionLayout};
use crate::scroll::{ScrollOffset, ScrollPixelOffset};
use crate::{
    CursorShape, DisplayPoint, DisplayRow, Editor, EditorSettings, EditorSnapshot, RowExt,
};
use collections::{HashMap, HashSet};
use cursor_animation::{
    CursorAnimationFrame, CursorViewport, CursorViewportLayout, LogicalCursorPosition,
};
use gpui::{App, Bounds, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window, point};
use settings::Settings;
use std::ops::Range;
use std::time::Instant;
use theme::{ActiveTheme, Appearance, PlayerColor};
use unicode_segmentation::UnicodeSegmentation;

pub(super) struct VisibleCursorsLayoutContext<'a> {
    pub(super) element: &'a EditorElement,
    pub(super) snapshot: &'a EditorSnapshot,
    pub(super) selections: &'a [(PlayerColor, Vec<SelectionLayout>)],
    pub(super) row_block_types: &'a HashMap<DisplayRow, bool>,
    pub(super) visible_display_row_range: &'a Range<DisplayRow>,
    pub(super) line_layouts: &'a [LineWithInvisibles],
    pub(super) redacted_ranges: &'a [Range<DisplayPoint>],
    pub(super) autoscroll_containing_element: bool,
    pub(super) em_width: Pixels,
    pub(super) viewport_layout: CursorViewportLayout,
}

struct CursorLayoutSession<'session, 'frame> {
    context: &'session VisibleCursorsLayoutContext<'frame>,
    editor: &'session mut Editor,
    show_local_cursors: bool,
    animation_enabled: bool,
    animation_context: Option<(CursorViewport, Instant)>,
    handled_animation_cursors: HashSet<usize>,
    request_animation_frame: bool,
    cursors: Vec<CursorLayout>,
    autoscroll_bounds: Option<Bounds<Pixels>>,
}

struct CursorRowLayout<'a> {
    layout: &'a LineWithInvisibles,
    position: DisplayPoint,
    column: usize,
    cell_width: Pixels,
    x: Pixels,
    y: Pixels,
}

pub(super) fn layout_visible_cursors(
    context: &VisibleCursorsLayoutContext<'_>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<CursorLayout> {
    let (cursors, autoscroll_bounds) = context.element.editor.update(cx, |editor, cx| {
        layout_editor_cursors(context, editor, window, cx)
    });

    if let Some(bounds) = autoscroll_bounds {
        window.request_autoscroll(bounds);
    }

    cursors
}

fn layout_editor_cursors<'session, 'frame>(
    context: &'session VisibleCursorsLayoutContext<'frame>,
    editor: &'session mut Editor,
    window: &mut Window,
    cx: &mut App,
) -> (Vec<CursorLayout>, Option<Bounds<Pixels>>) {
    let mut session = cursor_layout_state(context, editor, window, cx);

    for (player_color, selections) in context.selections {
        for selection in selections {
            layout_selection_cursor(&mut session, selection, player_color, window, cx);
        }
    }

    finish_cursor_animations(&mut session, window);

    (session.cursors, session.autoscroll_bounds)
}

fn cursor_layout_state<'session, 'frame>(
    context: &'session VisibleCursorsLayoutContext<'frame>,
    editor: &'session mut Editor,
    window: &mut Window,
    cx: &mut App,
) -> CursorLayoutSession<'session, 'frame> {
    let show_local_cursors = editor.show_local_cursors(window, cx);
    let animation_settings = EditorSettings::get_global(cx).cursor_animation;
    let animation_enabled = animation_settings.enabled && !cx.reduce_motion();
    let animation_context = animation_enabled.then(|| {
        (
            CursorViewport::from_layout(context.viewport_layout),
            Instant::now(),
        )
    });

    if animation_enabled {
        let newest_animation_selection_id = if editor.leader_id.is_none()
            && cursor_shape_supports_cursor_animation(editor.cursor_shape)
        {
            Some(editor.selections.newest_anchor().id)
        } else {
            None
        };

        editor
            .cursor_animations
            .reconcile_newest_selection(newest_animation_selection_id);
    } else {
        editor.cursor_animations.clear();
    }

    CursorLayoutSession {
        context,
        editor,
        show_local_cursors,
        animation_enabled,
        animation_context,
        handled_animation_cursors: HashSet::default(),
        request_animation_frame: false,
        cursors: Vec::new(),
        autoscroll_bounds: None,
    }
}

fn finish_cursor_animations(session: &mut CursorLayoutSession<'_, '_>, window: &mut Window) {
    if session.animation_enabled {
        session.editor.cursor_animations.capture_newest_state();
        let handled_animation_cursors = &session.handled_animation_cursors;
        session
            .editor
            .cursor_animations
            .retain(|selection_id| handled_animation_cursors.contains(&selection_id));
        if session.request_animation_frame {
            window.request_animation_frame();
        }
    }
}

fn layout_selection_cursor(
    session: &mut CursorLayoutSession<'_, '_>,
    selection: &SelectionLayout,
    player_color: &PlayerColor,
    window: &mut Window,
    cx: &mut App,
) {
    if !cursor_is_visible(session, selection) {
        return;
    }
    let Some(row) = cursor_row_layout(session, selection) else {
        return;
    };

    let (block_width, block_text) = cursor_block_text(session, selection, &row, window, cx);
    if selection.is_newest {
        update_newest_cursor_position(session, &row, block_width);
    }

    let mut cursor = CursorLayout {
        color: player_color.cursor,
        block_width,
        origin: point(row.x, row.y),
        line_height: session.context.viewport_layout.line_height,
        shape: selection.cursor_shape,
        block_text,
        cursor_name: None,
        animated_corners: None,
    };
    let cursor_name = selection.user_name.clone().map(|name| CursorName {
        string: name,
        color: session.context.element.style.background,
        is_top_row: row.position.row().0 == 0,
    });
    cursor.layout(
        session.context.viewport_layout.content_origin,
        cursor_name,
        window,
        cx,
    );
    update_cursor_animation(session, selection, &mut cursor, window);
    session.cursors.push(cursor);
}

fn cursor_is_visible(session: &CursorLayoutSession<'_, '_>, selection: &SelectionLayout) -> bool {
    let cursor_row = selection.head.row();
    if selection.is_local && !session.show_local_cursors {
        return false;
    }
    if !session
        .context
        .visible_display_row_range
        .contains(&cursor_row)
    {
        return false;
    }
    session.context.row_block_types.get(&cursor_row) != Some(&true)
}

fn cursor_row_layout<'frame>(
    session: &CursorLayoutSession<'_, 'frame>,
    selection: &SelectionLayout,
) -> Option<CursorRowLayout<'frame>> {
    let cursor_position = selection.head;
    let row_index = cursor_position
        .row()
        .minus(session.context.visible_display_row_range.start) as usize;
    let layout = session.context.line_layouts.get(row_index)?;
    let cursor_column = cursor_position.column() as usize;
    let alignment = layout.alignment_offset(
        session.context.element.style.text.text_align,
        session.context.viewport_layout.text_bounds.size.width,
    );
    let cursor_character_x = layout.x_for_index(cursor_column) + alignment;
    let next_column = layout.next_character_boundary(cursor_column);
    let cursor_next_x = layout.x_for_index(next_column) + alignment;
    let mut cell_width = (cursor_next_x - cursor_character_x).abs();
    if cell_width == Pixels::ZERO {
        cell_width = session.context.viewport_layout.em_advance;
    }

    let viewport = session.context.viewport_layout;
    let x: Pixels = cursor_character_x.min(cursor_next_x) - viewport.scroll_pixel_position.x.into();
    let y: Pixels = ((cursor_position.row().as_f64() - viewport.scroll_position.y)
        * ScrollPixelOffset::from(viewport.line_height))
    .into();

    Some(CursorRowLayout {
        layout,
        position: cursor_position,
        column: cursor_column,
        cell_width,
        x,
        y,
    })
}

fn cursor_block_text(
    session: &CursorLayoutSession<'_, '_>,
    selection: &SelectionLayout,
    row: &CursorRowLayout<'_>,
    window: &mut Window,
    cx: &mut App,
) -> (Pixels, Option<ShapedLine>) {
    let is_cursor_in_redacted_range = session
        .context
        .redacted_ranges
        .iter()
        .any(|range| range.start <= row.position && row.position < range.end);
    if selection.cursor_shape != CursorShape::Block || is_cursor_in_redacted_range {
        return (row.cell_width, None);
    }
    let Some(text) = cursor_block_text_content(session.context.snapshot, row.position) else {
        return (row.cell_width, None);
    };

    let is_ascii_whitespace_only = text.as_ref().chars().all(|c| c.is_ascii_whitespace());
    let len = text.len();

    let mut font = row
        .layout
        .font_id_for_index(row.column)
        .and_then(|cursor_font_id| window.text_system().get_font_for_id(cursor_font_id))
        .unwrap_or(session.context.element.style.text.font());
    font.features = session.context.element.style.text.font_features.clone();

    let color = block_cursor_text_color(cx);
    let shaped = window.text_system().shape_line(
        text,
        row.layout.font_size,
        &[TextRun {
            len,
            font,
            color,
            ..Default::default()
        }],
        None,
    );
    let block_width = if is_ascii_whitespace_only {
        row.cell_width
    } else {
        row.cell_width.max(shaped.width)
    };
    (block_width, Some(shaped))
}

fn cursor_block_text_content(
    snapshot: &EditorSnapshot,
    cursor_position: DisplayPoint,
) -> Option<SharedString> {
    snapshot.grapheme_at(cursor_position).or_else(|| {
        if snapshot.is_empty() {
            snapshot
                .placeholder_text()
                .and_then(|s| s.graphemes(true).next().map(|s| s.to_string().into()))
        } else {
            None
        }
    })
}

fn block_cursor_text_color(cx: &mut App) -> Hsla {
    // Invert the text color for the block cursor. Ensure that the text
    // color is opaque enough to be visible against the background color.
    //
    // 0.75 is an arbitrary threshold to determine if the background color is
    // opaque enough to use as a text color.
    //
    // TODO: In the future we should ensure themes have a `text_inverse` color.
    if cx.theme().colors().editor_background.a < 0.75 {
        match cx.theme().appearance {
            Appearance::Dark => Hsla::black(),
            Appearance::Light => Hsla::white(),
        }
    } else {
        cx.theme().colors().editor_background
    }
}

fn update_newest_cursor_position(
    session: &mut CursorLayoutSession<'_, '_>,
    row: &CursorRowLayout<'_>,
    block_width: Pixels,
) {
    let viewport = session.context.viewport_layout;
    let text_bounds = viewport.text_bounds;
    session.editor.pixel_position_of_newest_cursor = Some(point(
        text_bounds.origin.x + row.x + block_width / 2.,
        text_bounds.origin.y + row.y + viewport.line_height / 2.,
    ));

    if session.context.autoscroll_containing_element {
        let top = text_bounds.origin.y
            + ((row.position.row().as_f64() - viewport.scroll_position.y - 3.).max(0.)
                * ScrollPixelOffset::from(viewport.line_height))
            .into();
        let left = text_bounds.origin.x
            + ((row.position.column() as ScrollOffset - viewport.scroll_position.x - 3.).max(0.)
                * ScrollPixelOffset::from(session.context.em_width))
            .into();
        let bottom = text_bounds.origin.y
            + ((row.position.row().as_f64() - viewport.scroll_position.y + 4.)
                * ScrollPixelOffset::from(viewport.line_height))
            .into();
        let right = text_bounds.origin.x
            + ((row.position.column() as ScrollOffset - viewport.scroll_position.x + 4.)
                * ScrollPixelOffset::from(session.context.em_width))
            .into();

        session.autoscroll_bounds =
            Some(Bounds::from_corners(point(left, top), point(right, bottom)));
    }
}

fn update_cursor_animation(
    session: &mut CursorLayoutSession<'_, '_>,
    selection: &SelectionLayout,
    cursor: &mut CursorLayout,
    window: &mut Window,
) {
    if selection.is_local && cursor_shape_supports_cursor_animation(selection.cursor_shape) {
        if let Some((cursor_viewport, animation_now)) = session.animation_context {
            session.handled_animation_cursors.insert(selection.id);
            let target_bounds = window
                .pixel_snap_bounds(cursor.bounds(session.context.viewport_layout.content_origin));
            cursor.animated_corners = session.editor.cursor_animations.update_selection(
                selection.id,
                CursorAnimationFrame {
                    logical_position: LogicalCursorPosition {
                        row: selection.head.row().0,
                        column: selection.head.column(),
                    },
                    target_bounds,
                    viewport: cursor_viewport,
                },
                animation_now,
            );
            session.request_animation_frame |= cursor.animated_corners.is_some();
        }
    } else if session.animation_enabled && selection.is_local {
        session.editor.cursor_animations.remove(selection.id);
    }
}
