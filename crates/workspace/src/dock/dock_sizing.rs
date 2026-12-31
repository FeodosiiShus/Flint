use super::{Dock, DockPosition, PanelEntry, PanelHandle, PanelSizeState};
use gpui::{App, Axis, Context, Pixels, Window, px};
/// The least room a tool window keeps for itself when it is dragged or opened, so it stays
/// usable instead of becoming invisible. It is the editor's own horizontal minimum, so a
/// sidebar can still show its tabs.
pub(crate) const PANEL_MIN_SIZE: Pixels = px(160.);
/// The least room left for the editor beside or above a tool window.
pub(crate) const EDITOR_MIN_SIZE: Pixels = px(86.);

pub(crate) fn panel_minimum_size(panel: &dyn PanelHandle, window: &Window, cx: &App) -> Pixels {
    let own = panel.min_size(window, cx).unwrap_or(Pixels::ZERO);
    own.max(PANEL_MIN_SIZE)
}

pub(crate) fn uses_flexible_width(
    position: DockPosition,
    panel: &dyn PanelHandle,
    window: &Window,
    cx: &App,
) -> bool {
    position.axis() == Axis::Horizontal && panel.has_flexible_size(window, cx)
}

pub(crate) fn resize_entry(
    position: DockPosition,
    entry: &mut PanelEntry,
    size: Option<Pixels>,
    flex: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> (&'static str, PanelSizeState) {
    let minimum = panel_minimum_size(entry.panel.as_ref(), window, cx);
    let size = size.map(|size| size.max(minimum).round());
    if uses_flexible_width(position, entry.panel.as_ref(), window, cx) {
        entry.size_state.flex = flex;
    } else {
        entry.size_state.size = size;
    }
    entry.panel.size_state_changed(window, cx);
    (entry.panel.panel_key(), entry.size_state)
}

impl Dock {
    pub(crate) fn active_panel_minimum_size(&self, window: &Window, cx: &App) -> Pixels {
        self.active_panel_entry()
            .map(|entry| panel_minimum_size(entry.panel.as_ref(), window, cx))
            .unwrap_or(PANEL_MIN_SIZE)
    }

    /// Raises a size saved by an older version below the usable minimum back to that minimum,
    /// so opening the tool window makes it visible again instead of keeping it invisible. The
    /// correction is persisted, so the tiny size does not come back on the next open.
    pub(crate) fn correct_tiny_panel_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut corrected = Vec::new();
        for entry in &mut self.panel_entries {
            if uses_flexible_width(self.position, entry.panel.as_ref(), window, cx) {
                continue;
            }
            let minimum = panel_minimum_size(entry.panel.as_ref(), window, cx);
            if let Some(size) = entry.size_state.size
                && size < minimum
            {
                entry.size_state.size = Some(minimum);
                corrected.push((entry.panel.panel_key(), entry.size_state));
            }
        }
        if !corrected.is_empty() {
            for (panel_key, size_state) in corrected {
                self.persist_size_state(panel_key, size_state, cx);
            }
            cx.notify();
        }
    }
}
