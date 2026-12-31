use collections::HashSet;
use editor::{Editor, MultiBuffer, PathKey};
use gpui::{Context, Entity};
use itertools::Itertools as _;

use crate::ProjectDiagnosticsEditor;

/// Closes all excerpts of buffers that have no diagnostics anymore, are
/// saved, and — when `retain_selections` is set — hold no selection.
pub(crate) fn close_diagnosticless_buffers(
    editor: &Entity<Editor>,
    multibuffer: &Entity<MultiBuffer>,
    blocks: &collections::HashMap<text::BufferId, Vec<editor::display_map::CustomBlockId>>,
    retain_selections: bool,
    cx: &mut Context<ProjectDiagnosticsEditor>,
) {
    let snapshot = editor.update(cx, |editor, cx| editor.display_snapshot(cx));
    let selected_buffers = editor.update(cx, |editor, _| {
        editor
            .selections
            .all_anchors(&snapshot)
            .iter()
            .filter_map(|anchor| Some(snapshot.anchor_to_buffer_anchor(anchor.start)?.0.buffer_id))
            .collect::<HashSet<_>>()
    });
    for buffer_id in snapshot
        .excerpts()
        .map(|excerpt| excerpt.context.start.buffer_id)
        .dedup()
    {
        if retain_selections && selected_buffers.contains(&buffer_id) {
            continue;
        }
        let has_no_blocks = blocks
            .get(&buffer_id)
            .is_none_or(|blocks| blocks.is_empty());
        if !has_no_blocks {
            continue;
        }
        let Some(buffer) = multibuffer.read(cx).buffer(buffer_id) else {
            continue;
        };
        if buffer.read(cx).is_dirty() {
            continue;
        }
        multibuffer.update(cx, |b, cx| {
            b.remove_excerpts(PathKey::for_buffer(&buffer, cx), cx);
        });
    }
}
