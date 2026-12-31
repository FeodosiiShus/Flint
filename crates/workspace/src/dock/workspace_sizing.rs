use super::{DockPosition, DrawnDockSize, EDITOR_MIN_SIZE};
use crate::{Dock, Workspace};
use gpui::{App, Axis, Entity, Pixels, Size, Window, px};

impl Workspace {
    /// The size a dock is drawn at in stored panel units, for keyboard resize and
    /// the title bar: the drawn size the layout uses, so growing from it never
    /// replaces a larger chosen size that a narrow window cannot show.
    pub fn dock_drawn_panel_size(
        &self,
        position: DockPosition,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.drawn_sizes(position, window, cx)
            .map(|sizes| sizes.drawn)
    }

    pub(crate) fn dock_pair(&self, position: DockPosition) -> (&Entity<Dock>, &Entity<Dock>) {
        let opposite = match position {
            DockPosition::Left => DockPosition::Right,
            DockPosition::Right => DockPosition::Left,
            DockPosition::Bottom => position,
        };
        (
            self.dock_at_position(position),
            self.dock_at_position(opposite),
        )
    }

    pub(crate) fn editor_minimum_size(&self, position: DockPosition) -> Pixels {
        if position.axis() == Axis::Horizontal {
            px(crate::pane_group::HORIZONTAL_MIN_SIZE).max(EDITOR_MIN_SIZE)
        } else {
            EDITOR_MIN_SIZE
        }
    }

    /// The drawn container size of a dock and the most its container may take.
    pub(crate) fn drawn_sizes(
        &self,
        position: DockPosition,
        window: &Window,
        cx: &App,
    ) -> Option<DrawnDockSize> {
        let (dock_entity, opposite_entity) = self.dock_pair(position);
        let dock = dock_entity.read(cx);
        let opposite = opposite_entity.read(cx);
        dock.drawn_sizes(
            &opposite,
            self.center.full_height_column_count().max(1) as f32,
            self.editor_minimum_size(position),
            ui::IslandMetrics::current(cx).gap,
            self.current_size(window),
            window,
            cx,
        )
    }

    /// `self.bounds` is from the previous frame: while the window is being
    /// resized, the workspace has changed by as much as the window.
    fn current_size(&self, window: &Window) -> Size<Pixels> {
        let grown = window.viewport_size() - self.bounds_window_size;
        self.bounds.size + grown
    }

    /// The most a dock may take in stored panel units beside the other side
    /// and the editor, for clamping a resize that passed the guard.
    pub(crate) fn drawn_panel_maximum(
        &self,
        position: DockPosition,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        self.drawn_sizes(position, window, cx)
            .map(|sizes| sizes.maximum)
    }

    /// The size a keyboard resize starts from: the drawn size, so a keypress in
    /// a window too narrow for the chosen size starts from what is shown, and
    /// the resize guard keeps the chosen size when the result is no smaller.
    pub(crate) fn dock_size(&self, dock: &Dock, window: &Window, cx: &App) -> Option<Pixels> {
        self.dock_drawn_panel_size(dock.position(), window, cx)
    }

    /// The chosen size of a dock before the window has its say: the stored size
    /// or the default, and for a flexible panel the width its ratio gives.
    /// Switching between fixed and flexible starts from this, so a narrow
    /// window's drawn size never replaces the chosen one.
    pub(crate) fn dock_natural_panel_size(
        &self,
        position: DockPosition,
        window: &Window,
        cx: &App,
    ) -> Option<Pixels> {
        let (dock_entity, opposite_entity) = self.dock_pair(position);
        dock_entity.read(cx).natural_panel_size(
            &opposite_entity.read(cx),
            self.center.full_height_column_count().max(1) as f32,
            self.bounds.size.width,
            window,
            cx,
        )
    }

    /// Whether storing `size` would replace a larger chosen size with the size
    /// the window can currently show; only then is the chosen size kept.
    pub(crate) fn resize_keeps_chosen_size(
        &self,
        position: DockPosition,
        size: Pixels,
        window: &Window,
        cx: &App,
    ) -> bool {
        let (dock_entity, opposite_entity) = self.dock_pair(position);
        dock_entity.read(cx).resize_keeps_chosen_size(
            &opposite_entity.read(cx),
            self.center.full_height_column_count().max(1) as f32,
            self.editor_minimum_size(position),
            size,
            ui::IslandMetrics::current(cx).gap,
            self.current_size(window),
            window,
            cx,
        )
    }
}
