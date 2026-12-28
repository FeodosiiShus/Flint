use crate::{DisplayRow, Editor, EditorSnapshot, FILE_HEADER_HEIGHT, JumpData};
use collections::HashMap;
use gpui::{App, Entity, Pixels, px};
use multi_buffer::{Anchor, ExcerptBoundaryInfo};
use text::BufferId;
use ui::IconSize;

#[derive(Clone, Copy)]
pub(crate) struct BufferHeaderGeometry {
    pub height: Pixels,
    pub padding_y: Pixels,
    pub lock_size: IconSize,
}

impl BufferHeaderGeometry {
    pub(crate) fn new(is_diff: bool, line_height: Pixels) -> Self {
        if is_diff {
            Self {
                height: px(40.).min(FILE_HEADER_HEIGHT as f32 * line_height),
                padding_y: px(4.),
                lock_size: IconSize::Medium,
            }
        } else {
            Self {
                height: FILE_HEADER_HEIGHT as f32 * line_height,
                padding_y: px(6.),
                lock_size: IconSize::Small,
            }
        }
    }
}

pub(crate) fn buffer_header_geometry(
    editor: &Entity<Editor>,
    snapshot: &EditorSnapshot,
    buffer_id: BufferId,
    line_height: Pixels,
    cx: &App,
) -> BufferHeaderGeometry {
    let editor = editor.read(cx);
    let multi_buffer = editor.buffer.read(cx);
    let is_diff = multi_buffer.all_diff_hunks_expanded()
        && snapshot
            .buffer_snapshot()
            .diff_for_buffer_id(buffer_id)
            .is_some();
    BufferHeaderGeometry::new(is_diff, line_height)
}

pub(crate) fn header_jump_data(
    editor_snapshot: &EditorSnapshot,
    block_row_start: DisplayRow,
    height: u32,
    first_excerpt: &ExcerptBoundaryInfo,
    latest_selection_anchors: &HashMap<BufferId, Anchor>,
) -> JumpData {
    let multibuffer_snapshot = editor_snapshot.buffer_snapshot();
    let buffer = first_excerpt.buffer(multibuffer_snapshot);
    let (jump_anchor, jump_buffer, excerpt_start) = if let Some(anchor) =
        latest_selection_anchors.get(&first_excerpt.buffer_id())
        && let Some((jump_anchor, selection_buffer)) =
            multibuffer_snapshot.anchor_to_buffer_anchor(*anchor)
    {
        let jump_offset = text::ToOffset::to_offset(&jump_anchor, selection_buffer);
        let selection_excerpt_start = multibuffer_snapshot
            .excerpts_for_buffer(jump_anchor.buffer_id)
            .find(|excerpt| {
                let start = text::ToOffset::to_offset(&excerpt.context.start, selection_buffer);
                let end = text::ToOffset::to_offset(&excerpt.context.end, selection_buffer);
                start <= jump_offset && jump_offset <= end
            })
            .map(|excerpt| excerpt.context.start)
            .unwrap_or(first_excerpt.range.context.start);
        (jump_anchor, selection_buffer, selection_excerpt_start)
    } else {
        (
            first_excerpt.range.primary.start,
            buffer,
            first_excerpt.range.context.start,
        )
    };
    let jump_position = language::ToPoint::to_point(&jump_anchor, jump_buffer);
    let rows_from_excerpt_start = if jump_anchor == excerpt_start {
        0
    } else {
        let excerpt_start_point = language::ToPoint::to_point(&excerpt_start, jump_buffer);
        jump_position.row.saturating_sub(excerpt_start_point.row)
    };

    let line_offset_from_top = (block_row_start.0 + height + rows_from_excerpt_start)
        .saturating_sub(
            editor_snapshot
                .scroll_anchor
                .scroll_position(&editor_snapshot.display_snapshot)
                .y as u32,
        );

    JumpData::MultiBufferPoint {
        anchor: jump_anchor,
        position: jump_position,
        line_offset_from_top,
    }
}
