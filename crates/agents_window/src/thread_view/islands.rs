//! The surfaces around the conversation, and when their clocks run.

use super::*;

/// A side panel whose island has its place from the first frame on, and whose content comes in on
/// it. An island that faded in would leave a hole in the window until it is there.
pub(crate) fn present_island(
    presence: &SurfacePresence,
    id: &'static str,
    edge: PanelEdge,
    content: impl IntoElement,
    cx: &App,
) -> AnyElement {
    if presence.is_shown() {
        outlined_island(presence.present_side_panel(id, edge, content, cx), cx).into_any_element()
    } else {
        presence.present_side_panel(id, edge, outlined_island(content, cx), cx)
    }
}

/// Whether a clock in this thread needs a new frame.
pub(crate) fn needs_ticks(thread: &AgentThread) -> bool {
    matches!(thread.status, ThreadStatus::Working { .. })
        || thread.children.any_running()
        || thread.has_background_work()
        || thread
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }))
}
