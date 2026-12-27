//! Where a panel beside the conversation goes.

use super::*;

pub(super) fn panel_placement(room: Pixels, preferred: Pixels, gap: Pixels) -> PanelPlacement {
    if room <= px(0.) {
        return PanelPlacement::Beside(preferred);
    }
    let beside = room - gap - MIN_CONVERSATION_WIDTH;
    if beside >= px(inspector::INSPECTOR_MIN_WIDTH) {
        PanelPlacement::Beside(preferred.min(beside))
    } else {
        PanelPlacement::OverConversation
    }
}
