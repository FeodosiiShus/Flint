//! The colours of the change marks in the gutter and on the scrollbar. Dark themes draw them
//! quieter than the colours of changed file names, so that they don't compete with the code.

use buffer_diff::DiffHunkStatusKind;
use gpui::{Hsla, PaintQuad};
use theme::{Appearance, Theme};

const ADDED_OPACITY: f32 = 0.6;
const MODIFIED_LIGHTENING: f32 = 0.25;
const MODIFIED_OPACITY: f32 = 0.65;
const SCROLLBAR_MARKER_OPACITY: f32 = 0.5;

/// Blue for a changed line in dark themes, whatever colour they give to changed files.
pub(super) fn gutter_marker_color(kind: DiffHunkStatusKind, theme: &Theme) -> Hsla {
    let colors = theme.colors();
    let is_dark = theme.appearance() == Appearance::Dark;
    match kind {
        DiffHunkStatusKind::Added if is_dark => colors.version_control_added.opacity(ADDED_OPACITY),
        DiffHunkStatusKind::Added => colors.version_control_added,
        DiffHunkStatusKind::Modified if is_dark => theme
            .status()
            .info
            .blend(gpui::white().opacity(MODIFIED_LIGHTENING))
            .opacity(MODIFIED_OPACITY),
        DiffHunkStatusKind::Modified => colors.version_control_modified,
        DiffHunkStatusKind::Deleted => colors.version_control_deleted,
    }
}

pub(super) fn mute_scrollbar_markers(markers: &mut [PaintQuad], theme: &Theme) {
    if theme.appearance() == Appearance::Dark {
        for marker in markers {
            marker.background = marker.background.opacity(SCROLLBAR_MARKER_OPACITY);
        }
    }
}
