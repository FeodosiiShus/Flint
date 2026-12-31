use super::{Dock, DockPosition, PanelEntry, PanelHandle, PanelSizeState};
use gpui::{App, Axis, Context, Pixels, Window, px};
use std::sync::Arc;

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

/// The drawn container size of a dock and the most its container may take: how much
/// room the dock takes in the layout, beside the other side and the editor. For the
/// right side the container includes the island gap; for the bottom side, the gap
/// above the island.
#[derive(Clone, Copy)]
pub(crate) struct DrawnDockSize {
    pub drawn: Pixels,
    pub maximum: Pixels,
}

impl DrawnDockSize {
    /// The drawn size and the maximum, without the island gap inside the container.
    pub(crate) fn panel_sizes(self, island_gap: Pixels) -> (Pixels, Pixels) {
        (
            (self.drawn - island_gap).max(Pixels::ZERO),
            (self.maximum - island_gap).max(Pixels::ZERO),
        )
    }
}

/// One side's chosen container size before the window has its say: the stored size
/// plus the island gap, or the default size plus the gap when none was chosen. For
/// a flexible panel it is the width its ratio gives.
fn natural_container_size(
    dock: &Dock,
    opposite: &Dock,
    center_columns: f32,
    workspace_width: Pixels,
    island_gap: Pixels,
    window: &Window,
    cx: &App,
) -> Pixels {
    // The chosen size of the active panel, open or closed: switching modes
    // while closed starts from what the user chose, even though nothing is
    // drawn then.
    let panel = dock.active_panel();
    let state = panel
        .and_then(|panel| dock.stored_panel_size_state(panel.as_ref()))
        .unwrap_or_default();
    if let Some(panel) = panel
        && uses_flexible_width(dock.position, panel.as_ref(), window, cx)
        && let Some(flex) = state
            .flex
            .or_else(|| dock_flex_default(dock, opposite, center_columns))
    {
        let flex = flex.max(0.001).min(1_000_000.);
        let opposite_flex = opposite_flexible_ratio(opposite, dock, center_columns, window, cx);
        if let Some(opposite_flex) = opposite_flex {
            let total = flex + center_columns + opposite_flex.max(0.001);
            return (flex / total * workspace_width + island_gap).max(Pixels::ZERO);
        }
        let opposite_width = opposite_drawn_container_for_natural(opposite, window, cx);
        let available = (workspace_width - opposite_width).max(Pixels::ZERO);
        return (flex / (flex + center_columns) * available + island_gap).max(Pixels::ZERO);
    }
    let panel_size = panel
        .and_then(|panel| state.size.or_else(|| Some(panel.default_size(window, cx))))
        .unwrap_or(PANEL_MIN_SIZE);
    panel_size + island_gap
}

fn dock_flex_default(_dock: &Dock, _opposite: &Dock, _center_columns: f32) -> Option<f32> {
    Some(1.0)
}

fn opposite_flexible_ratio(
    opposite: &Dock,
    _dock: &Dock,
    _center_columns: f32,
    window: &Window,
    cx: &App,
) -> Option<f32> {
    let panel = opposite.visible_panel()?;
    if !uses_flexible_width(opposite.position, panel.as_ref(), window, cx) {
        return None;
    }
    let state = opposite
        .stored_panel_size_state(panel.as_ref())
        .unwrap_or_default();
    Some(state.flex.unwrap_or(1.0).max(0.001))
}

fn opposite_drawn_container_for_natural(opposite: &Dock, window: &Window, cx: &App) -> Pixels {
    let Some(panel) = opposite.visible_panel() else {
        return Pixels::ZERO;
    };
    let state = opposite
        .stored_panel_size_state(panel.as_ref())
        .unwrap_or_default();
    if uses_flexible_width(opposite.position, panel.as_ref(), window, cx) {
        // The opposite side shares by ratio; its natural width is covered by the
        // ratio branch in `natural_container_size`, so nothing is reserved here.
        return Pixels::ZERO;
    }
    state.size.unwrap_or_else(|| panel.default_size(window, cx))
}

/// The drawn container size of the opposite side, for reserving its room: its
/// chosen size kept between its own usable minimum and the viewport, or zero
/// while it is closed.
pub(crate) fn opposite_drawn_container(
    opposite: &Dock,
    gap: Pixels,
    window: &Window,
    cx: &App,
) -> Pixels {
    let Some(panel) = opposite.visible_panel() else {
        return Pixels::ZERO;
    };
    let minimum = opposite.visible_panel_minimum_container(gap, window, cx);
    let state = opposite
        .stored_panel_size_state(panel.as_ref())
        .unwrap_or_default();
    let chosen = if uses_flexible_width(opposite.position, panel.as_ref(), window, cx) {
        // A flexible opposite side may take the whole window by ratio; reserving
        // only its minimum keeps this side usable, and the flexible side is
        // capped by its own maximum against this side's minimum.
        minimum
    } else {
        state.size.unwrap_or_else(|| panel.default_size(window, cx)) + opposite.island_gap(gap)
    };
    let viewport = window.viewport_size();
    let along = if opposite.position.axis() == Axis::Vertical {
        viewport.height
    } else {
        viewport.width
    };
    chosen.clamp(minimum, along.max(minimum))
}

/// Keeps `natural` between the panel's usable minimum container size and what
/// fits in `viewport` beside `opposite_drawn` and an editor keeping
/// `editor_minimum`, with `gap_budget` for the frame gaps around the islands.
/// The minimum wins when the window cannot hold every minimum.
fn clamp_container(
    natural: Pixels,
    minimum: Pixels,
    opposite_drawn: Pixels,
    viewport: Pixels,
    editor_minimum: Pixels,
    gap_budget: Pixels,
) -> DrawnDockSize {
    let maximum = (viewport - editor_minimum - opposite_drawn - gap_budget).max(minimum);
    DrawnDockSize {
        drawn: natural.clamp(minimum, maximum),
        maximum,
    }
}

impl Dock {
    /// The minimum container size of the visible panel: its usable minimum plus,
    /// on the right side, the gap its island sits behind inside the container.
    pub(crate) fn visible_panel_minimum_container(
        &self,
        gap: Pixels,
        window: &Window,
        cx: &App,
    ) -> Pixels {
        let minimum = self
            .visible_panel()
            .map(|panel| panel_minimum_size(panel.as_ref(), window, cx))
            .unwrap_or(PANEL_MIN_SIZE);
        minimum + self.island_gap(gap)
    }

    /// The gap inside this dock's container around its island: beside a right
    /// panel and above the bottom island; the left side lies on the frame.
    pub(crate) fn island_gap(&self, gap: Pixels) -> Pixels {
        match self.position {
            DockPosition::Left => Pixels::ZERO,
            DockPosition::Right | DockPosition::Bottom => gap,
        }
    }

    fn panel_and_state(
        &self,
        panel: &Arc<dyn PanelHandle>,
        window: &Window,
        cx: &App,
    ) -> (Arc<dyn PanelHandle>, PanelSizeState) {
        let mut state = self
            .stored_panel_size_state(panel.as_ref())
            .unwrap_or_default();
        if uses_flexible_width(self.position, panel.as_ref(), window, cx) && state.flex.is_none() {
            state.flex = Some(1.0);
        }
        (panel.clone(), state)
    }

    fn visible_panel_and_state(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<(Arc<dyn PanelHandle>, PanelSizeState)> {
        if !self.is_open() {
            return None;
        }
        let panel = self.visible_panel()?;
        Some(self.panel_and_state(panel, window, cx))
    }

    /// The active panel and its stored state, open or closed. The chosen size
    /// survives closing, so switching modes while closed starts from it, while
    /// the drawn size above stays unknown while closed.
    fn active_panel_and_state(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<(Arc<dyn PanelHandle>, PanelSizeState)> {
        let panel = self.active_panel()?;
        Some(self.panel_and_state(panel, window, cx))
    }

    /// The drawn container size of this dock and the most it may take, beside
    /// `opposite` and an editor keeping `editor_minimum` in a window whose size
    /// is read from `window`. The stored size is left untouched, so the chosen
    /// size comes back when the window grows. `None` while the dock is closed.
    pub(crate) fn drawn_sizes(
        &self,
        opposite: &Dock,
        center_columns: f32,
        editor_minimum: Pixels,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<DrawnDockSize> {
        let (panel, state) = self.visible_panel_and_state(window, cx)?;
        let viewport = window.viewport_size();
        let island_gap = self.island_gap(gap);
        if self.position.axis() == Axis::Vertical {
            let minimum = panel_minimum_size(panel.as_ref(), window, cx) + island_gap;
            let natural = state.size.unwrap_or_else(|| panel.default_size(window, cx)) + island_gap;
            return Some(clamp_container(
                natural,
                minimum,
                Pixels::ZERO,
                viewport.height,
                editor_minimum,
                gap,
            ));
        }
        let natural = natural_container_size(
            self,
            opposite,
            center_columns,
            workspace_width,
            island_gap,
            window,
            cx,
        );
        let minimum = self.visible_panel_minimum_container(gap, window, cx);
        let opposite_drawn = opposite_drawn_container(opposite, gap, window, cx);
        Some(clamp_container(
            natural,
            minimum,
            opposite_drawn,
            viewport.width,
            editor_minimum,
            gap * 3.,
        ))
    }

    /// The chosen size of this dock in stored panel units before the window has
    /// its say: the stored size or the default, and for a flexible panel the
    /// width its ratio gives in this window. Unlike the drawn size this is
    /// also known while the dock is closed, so switching modes while closed
    /// keeps the chosen size.
    pub(crate) fn natural_panel_size(
        &self,
        opposite: &Dock,
        center_columns: f32,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        let (panel, state) = self.active_panel_and_state(window, cx)?;
        if self.position.axis() == Axis::Vertical {
            return Some(state.size.unwrap_or_else(|| panel.default_size(window, cx)));
        }
        let island_gap = self.island_gap(gap);
        let container = natural_container_size(
            self,
            opposite,
            center_columns,
            workspace_width,
            island_gap,
            window,
            cx,
        );
        Some((container - island_gap).max(Pixels::ZERO))
    }

    /// The flexible ratio that gives `size` for this dock in a window of
    /// `workspace_width` beside `center_columns` editor columns and the
    /// opposite side: the inverse of the width a ratio gives.
    pub(crate) fn flex_for_size(
        &self,
        size: Pixels,
        opposite: &Dock,
        center_columns: f32,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<f32> {
        if workspace_width <= Pixels::ZERO {
            return None;
        }
        let (opposite_flex, opposite_width) = match opposite_panel_and_state(opposite, window, cx) {
            Some((panel, state)) => {
                let flex = state.flex;
                let width = state.size.unwrap_or_else(|| panel.default_size(window, cx));
                (flex, width)
            }
            None => (None, Pixels::ZERO),
        };
        if let Some(opposite_flex) = opposite_flex {
            let size = size.clamp(Pixels::ZERO, (workspace_width - px(1.)).max(Pixels::ZERO));
            let remaining = (workspace_width - size).max(px(1.));
            return Some((size * (center_columns + opposite_flex) / remaining).max(0.));
        }
        let available = (workspace_width - opposite_width).max(px(6.));
        let remaining = (available - size).max(px(1.));
        Some((size * center_columns / remaining).max(0.))
    }

    /// The drawn size and the chosen size of this dock in stored panel units:
    /// what is shown now, and what the user chose before the window had its say.
    pub(crate) fn drawn_and_natural_panel_sizes(
        &self,
        opposite: &Dock,
        center_columns: f32,
        editor_minimum: Pixels,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<(Pixels, Pixels)> {
        let drawn = self.drawn_panel_size(
            opposite,
            center_columns,
            editor_minimum,
            gap,
            workspace_width,
            window,
            cx,
        )?;
        let chosen =
            self.natural_panel_size(opposite, center_columns, gap, workspace_width, window, cx)?;
        Some((drawn, chosen))
    }

    /// The drawn size of this dock in stored panel units: the panel width for a
    /// side, the panel height for the bottom. `None` while the dock is closed.
    pub(crate) fn drawn_panel_size(
        &self,
        opposite: &Dock,
        center_columns: f32,
        editor_minimum: Pixels,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.drawn_sizes(
            opposite,
            center_columns,
            editor_minimum,
            gap,
            workspace_width,
            window,
            cx,
        )
        .map(|sizes| sizes.panel_sizes(self.island_gap(gap)).0)
    }

    /// The most this dock may take in stored panel units beside the other side
    /// and the editor.
    pub(crate) fn drawn_panel_maximum(
        &self,
        opposite: &Dock,
        center_columns: f32,
        editor_minimum: Pixels,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.drawn_sizes(
            opposite,
            center_columns,
            editor_minimum,
            gap,
            workspace_width,
            window,
            cx,
        )
        .map(|sizes| sizes.panel_sizes(self.island_gap(gap)).1)
    }

    /// Whether storing `size`, already kept between the usable minimum and
    /// the most this dock may take, would replace a larger chosen size with
    /// the size the window can currently show. Only then is the chosen size
    /// kept, so it comes back when the window grows; a resize to any other
    /// size is the user's new choice.
    pub(crate) fn resize_keeps_chosen_size(
        &self,
        opposite: &Dock,
        center_columns: f32,
        editor_minimum: Pixels,
        size: Pixels,
        gap: Pixels,
        workspace_width: Pixels,
        window: &Window,
        cx: &App,
    ) -> bool {
        let Some((drawn, chosen)) = self.drawn_and_natural_panel_sizes(
            opposite,
            center_columns,
            editor_minimum,
            gap,
            workspace_width,
            window,
            cx,
        ) else {
            return false;
        };
        size == drawn && chosen > drawn
    }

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

/// The visible panel of `opposite` and its stored size state, with the
/// default ratio filled in for a flexible panel that has none yet.
pub(crate) fn opposite_panel_and_state(
    opposite: &Dock,
    window: &Window,
    cx: &App,
) -> Option<(Arc<dyn PanelHandle>, PanelSizeState)> {
    let panel = opposite.visible_panel()?;
    let mut state = opposite
        .stored_panel_size_state(panel.as_ref())
        .unwrap_or_default();
    if state.flex.is_none() && uses_flexible_width(opposite.position, panel.as_ref(), window, cx) {
        state.flex = Some(1.0);
    }
    Some((panel.clone(), state))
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
