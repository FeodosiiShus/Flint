use sum_tree::Bias;

use crate::{DisplayPoint, DisplayRow, element::PositionMap};

pub(super) fn is_gutter_hover_target(
    position_map: &PositionMap,
    valid_point: DisplayPoint,
    hovered_row: DisplayRow,
) -> bool {
    let snapshot = &position_map.snapshot;
    let is_block_row = snapshot
        .row_infos(hovered_row)
        .next()
        .is_some_and(|row_info| {
            row_info.buffer_row.is_none() && row_info.wrapped_buffer_row.is_none()
        });
    if is_block_row {
        return false;
    }

    let buffer_anchor = snapshot.display_point_to_anchor(valid_point, Bias::Left);
    snapshot
        .buffer_snapshot()
        .anchor_to_buffer_anchor(buffer_anchor)
        .is_some_and(|(_, buffer_snapshot)| {
            project::File::from_dyn(buffer_snapshot.file()).is_some()
        })
}
