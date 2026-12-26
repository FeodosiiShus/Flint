//! What opens and closes the side panel, where it goes and how wide it is.

use std::time::Duration;

use db::kvp::KeyValueStore;
use gpui::{ClickEvent, DragMoveEvent, Empty, MouseButton, MouseUpEvent, Task, actions};
use ui::{IconButtonShape, IslandMetrics, ResizeHandle, Tooltip};
use util::ResultExt as _;

use super::*;

actions!(
    agents_window,
    [
        /// Gives the side panel the whole room of the session, or takes it back.
        ToggleReviewExpanded
    ]
);

/// How much of the session's room the panel takes until the user chooses a width.
const DEFAULT_SHARE: f32 = 0.58;
const WIDTH_KEY: &str = "agents_window_side_panel_width";
/// How long the width rests before it is saved.
const WIDTH_SAVE_DELAY: Duration = Duration::from_millis(300);

/// The width the user chose for the side panel, one for all sessions of a window.
pub(crate) struct PanelSize {
    width: Option<Pixels>,
    _save: Task<()>,
}

impl PanelSize {
    pub(crate) fn load(cx: &App) -> Self {
        let width = KeyValueStore::global(cx)
            .read_kvp(WIDTH_KEY)
            .log_err()
            .flatten()
            .and_then(|width| width.parse::<f32>().log_err())
            .filter(|width| width.is_finite())
            .map(px);
        Self {
            width,
            _save: Task::ready(()),
        }
    }

    fn set(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if self.width == width {
            return;
        }
        self.width = width;
        self._save = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(WIDTH_SAVE_DELAY).await;
            cx.update(|cx| {
                let store = KeyValueStore::global(cx);
                db::write_and_log(cx, move || async move {
                    match width {
                        Some(width) => {
                            let width = width.as_f32().to_string();
                            store.write_kvp(WIDTH_KEY.to_string(), width).await
                        }
                        None => store.delete_kvp(WIDTH_KEY.to_string()).await,
                    }
                });
            });
        });
        cx.notify();
    }
}

/// What a session keeps about its side panel.
#[derive(Default)]
pub(super) struct SidePanel {
    size: Option<Entity<PanelSize>>,
    _size_changes: Option<Subscription>,
    /// Whether the panel has the whole room. Not kept: a panel opens beside the conversation.
    expanded: bool,
}

/// The payload of a drag on the panel's edge.
#[derive(Clone)]
pub(super) struct DraggedSidePanel;

impl Render for DraggedSidePanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl PanelPlacement {
    /// How wide the panel is in a view of `room`.
    pub(super) fn width(self, room: Pixels) -> Pixels {
        match self {
            PanelPlacement::Beside(width) => width,
            PanelPlacement::OverConversation => room,
        }
    }
}

impl ThreadView {
    /// Makes the panel as wide as `size` says, and follows it.
    pub(crate) fn share_panel_size(&mut self, size: Entity<PanelSize>, cx: &mut Context<Self>) {
        self.side_panel._size_changes = Some(cx.observe(&size, |_, _, cx| cx.notify()));
        self.side_panel.size = Some(size);
    }

    /// Where the panel goes while the user has not expanded it.
    fn placement_beside(&self, room: Pixels, cx: &App) -> PanelPlacement {
        let chosen = self
            .side_panel
            .size
            .as_ref()
            .and_then(|size| size.read(cx).width);
        let preferred = chosen
            .unwrap_or(room * DEFAULT_SHARE)
            .max(px(inspector::INSPECTOR_MIN_WIDTH));
        panel_placement(room, preferred, IslandMetrics::current(cx).column_gap)
    }

    pub(super) fn placement(&self, room: Pixels, cx: &App) -> PanelPlacement {
        let thread = self.thread.read(cx);
        // What the agent asks has to stay in sight.
        let awaits_answer = !thread.permissions.is_empty() || !thread.elicitations.is_empty();
        if self.side_panel.expanded && !awaits_answer {
            return PanelPlacement::OverConversation;
        }
        self.placement_beside(room, cx)
    }

    /// Whether the panel offers to expand, and if so whether it is expanded.
    pub(super) fn expand_button_state(&self, room: Pixels, cx: &App) -> Option<bool> {
        matches!(self.placement_beside(room, cx), PanelPlacement::Beside(_))
            .then(|| matches!(self.placement(room, cx), PanelPlacement::OverConversation))
    }

    pub fn toggle_expanded(
        &mut self,
        _: &ToggleReviewExpanded,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = self.room.get();
        if !self.review_open || self.expand_button_state(room, cx).is_none() {
            cx.propagate();
            return;
        }
        self.side_panel.expanded = !self.side_panel.expanded;
        cx.notify();
    }

    fn resize_panel(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if let Some(size) = &self.side_panel.size {
            size.update(cx, |size, cx| size.set(width, cx));
        }
    }

    pub(super) fn drag_panel_edge(
        &mut self,
        event: &DragMoveEvent<DraggedSidePanel>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gap = IslandMetrics::current(cx).column_gap;
        let widest = self.room.get() - gap - MIN_CONVERSATION_WIDTH;
        let narrowest = px(inspector::INSPECTOR_MIN_WIDTH);
        let width = event.bounds.right() - event.event.position.x - gap / 2.;
        self.resize_panel(Some(width.min(widest).max(narrowest)), cx);
    }

    /// The edge that is dragged, in the gap beside the panel.
    pub(super) fn panel_handle(&self, shown: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let gap = IslandMetrics::current(cx).column_gap;
        shown.then(|| {
            let handle = ResizeHandle::between_columns("agents-panel-resize-handle")
                .debug_selector(|| "agents-panel-resize-handle".into())
                .on_drag(DraggedSidePanel, |dragged, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| dragged.clone())
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseUpEvent, _, cx| {
                        if event.click_count == 2 {
                            this.resize_panel(None, cx);
                            cx.stop_propagation();
                        }
                    }),
                );
            gpui::deferred(
                div()
                    .absolute()
                    .top_0()
                    .left(-(gap + ResizeHandle::GRAB_WIDTH) / 2.)
                    .h_full()
                    .child(handle),
            )
            .into_any_element()
        })
    }

    /// Whether the side panel is open with the folder's files in it, in a view of `room`.
    pub(crate) fn shows_files(&self, room: Pixels, cx: &App) -> bool {
        let width = self.placement(room, cx).width(room);
        self.review_panel()
            .is_some_and(|inspector| inspector.read(cx).shows_tree(width))
    }

    /// Shows the side panel with the folder's files, or closes it when they are in it already.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_files(self.room.get(), cx) {
            self.toggle_review(&ToggleReview, window, cx);
        } else if let Some(inspector) = self.inspector(window, cx) {
            self.open_review(window, cx);
            inspector.update(cx, |inspector, cx| inspector.request_tree(cx));
        }
    }

    pub(super) fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.review_open, true) {
            // Here and not on closing, so that the panel does not change while it goes.
            self.side_panel.expanded = false;
            if let Some(inspector) = &self.inspector {
                inspector.update(cx, |inspector, _| inspector.forget_tree_request());
            }
            self.read_review_again(window, cx);
        }
        cx.notify();
    }

    /// Tells the view how wide it is about to be drawn. Measured, it is only known afterwards, and
    /// the panel would have the width of the last frame.
    pub(crate) fn set_room(&self, room: Pixels) {
        self.room.set(room);
    }

    pub(super) fn measure_room(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let room = self.room.clone();
        let view = cx.weak_entity();
        let review_open = self.review_open;
        canvas(
            move |bounds, window, cx| {
                let has_changed = (room.get() - bounds.size.width).abs() >= px(1.);
                if has_changed {
                    room.set(bounds.size.width);
                }
                if has_changed && review_open {
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

/// The header's button for [`ThreadView::browse_files`].
pub(crate) fn browse_files_button(
    view: Option<WeakEntity<ThreadView>>,
    files_shown: bool,
) -> impl IntoElement {
    div()
        .debug_selector(|| "browse-session-files".into())
        .child(
            IconButton::new("browse-session-files", IconName::FolderOpen)
                .icon_size(IconSize::Small)
                .toggle_state(files_shown)
                .tooltip(Tooltip::text("Browse Files"))
                .on_click(move |_, window, cx| {
                    let Some(view) = &view else { return };
                    view.update(cx, |view, cx| view.browse_files(window, cx))
                        .ok();
                }),
        )
}

/// The button in the panel's tabs for [`ToggleReviewExpanded`].
pub(crate) fn expand_button(
    expanded: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (icon, label) = if expanded {
        (IconName::Minimize, "Restore Panel")
    } else {
        (IconName::Maximize, "Expand Panel")
    };
    let selector = if expanded {
        "inspector-restore"
    } else {
        "inspector-expand"
    };
    div()
        .flex_none()
        .debug_selector(move || selector.into())
        .child(
            IconButton::new("inspector-expand", icon)
                .shape(IconButtonShape::Square)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::for_action_title(label, &ToggleReviewExpanded))
                .on_click(on_click),
        )
}

#[cfg(test)]
mod resize_tests;
#[cfg(test)]
mod tests;
