//! Where the panel with the changes stands and how wide it is.

use std::time::Duration;

use db::kvp::KeyValueStore;
use gpui::{DragMoveEvent, Global, MouseButton, MouseUpEvent, StyleRefinement, Task, deferred};
use ui::{IslandMetrics, PanelEdge, ResizeHandle, SurfaceMotion, prelude::*};
use util::ResultExt as _;

use super::{ThreadView, present_island};
use crate::inspector::{self, PanelLayout};

const MIN_CONVERSATION_WIDTH: Pixels = px(360.);
/// The least share of the room the panel takes until the user chooses a width.
const DEFAULT_SHARE: f32 = 0.5;
const SHARE_KEY: &str = "agents_window_review_share";
const SAVE_DELAY: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PanelPlacement {
    Beside(Pixels),
    OverConversation,
}

fn panel_placement(room: Pixels, preferred: Pixels, gap: Pixels) -> PanelPlacement {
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

/// The width the panel asks for. A chosen one is a share of the room, so that the panel grows
/// with it, for example when the sidebar is hidden.
fn preferred_width(room: Pixels, viewport_width: Pixels, share: Option<f32>) -> Pixels {
    let default = inspector::panel_width(viewport_width);
    if room <= px(0.) {
        return default;
    }
    match share {
        Some(share) => (room * share).max(px(inspector::INSPECTOR_MIN_WIDTH)),
        None => default.max(room * DEFAULT_SHARE),
    }
}

/// The width the user chose, for every session and across restarts.
struct ReviewShare {
    share: Option<f32>,
    _save: Task<()>,
}

impl Global for ReviewShare {}

fn chosen_share(cx: &mut App) -> Option<f32> {
    if !cx.has_global::<ReviewShare>() {
        let share = KeyValueStore::global(cx)
            .read_kvp(SHARE_KEY)
            .log_err()
            .flatten()
            .and_then(|share| share.parse::<f32>().log_err())
            .filter(|share| share.is_finite());
        cx.set_global(ReviewShare {
            share,
            _save: Task::ready(()),
        });
    }
    cx.global::<ReviewShare>().share
}

fn choose_share(share: Option<f32>, cx: &mut App) {
    if chosen_share(cx) == share {
        return;
    }
    let save = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(|cx| {
            let store = KeyValueStore::global(cx);
            db::write_and_log(cx, move || async move {
                match share {
                    Some(share) => {
                        store
                            .write_kvp(SHARE_KEY.to_string(), share.to_string())
                            .await
                    }
                    None => store.delete_kvp(SHARE_KEY.to_string()).await,
                }
            });
        });
    });
    cx.set_global(ReviewShare { share, _save: save });
}

#[derive(Clone)]
pub(super) struct DraggedReviewPanel;

impl Render for DraggedReviewPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

pub(super) struct PlacedReview {
    pub(super) covered: bool,
    pub(super) width: Pixels,
    /// `None` while the panel is closed.
    pub(super) layout: Option<PanelLayout>,
}

impl ThreadView {
    /// Works out where the panel goes and tells it its width.
    pub(super) fn place_review(&mut self, window: &Window, cx: &mut Context<Self>) -> PlacedReview {
        let gap = IslandMetrics::current(cx).column_gap;
        let room = self.room.get();
        let preferred = preferred_width(room, window.viewport_size().width, chosen_share(cx));
        let fitted = panel_placement(room, preferred, gap);
        let expanded = self.review_expanded && room > px(0.);
        let placement = if expanded {
            PanelPlacement::OverConversation
        } else {
            fitted
        };
        #[cfg(test)]
        if self.review_open {
            self.placements.push(placement);
        }
        let covers = placement == PanelPlacement::OverConversation;
        let thread = self.thread.read(cx);
        let awaits_answer = !thread.permissions.is_empty() || !thread.elicitations.is_empty();
        let review_open = self.review_panel().is_some() && !(covers && awaits_answer);
        let width = match placement {
            PanelPlacement::Beside(width) => width,
            PanelPlacement::OverConversation => room,
        };
        let layout = review_open.then(|| match fitted {
            PanelPlacement::OverConversation => PanelLayout::Covering,
            PanelPlacement::Beside(_) if expanded => PanelLayout::Expanded,
            PanelPlacement::Beside(_) => PanelLayout::Beside,
        });
        if let Some((inspector, layout)) = self.review_panel().cloned().zip(layout) {
            inspector.update(cx, |inspector, cx| inspector.place(width, layout, cx));
        }
        PlacedReview {
            covered: review_open && covers,
            width,
            layout,
        }
    }

    pub(super) fn review_slot(
        &mut self,
        width: Pixels,
        layout: Option<PanelLayout>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let review_open = layout.is_some();
        self.review_presence
            .sync(review_open, SurfaceMotion::side_panel(PanelEdge::Right), cx);
        let inspector = self
            .inspector
            .as_ref()
            .filter(|_| self.review_presence.is_mounted())?
            .clone();
        let handle = (layout == Some(PanelLayout::Beside)).then(|| Self::render_review_handle(cx));
        let slot = div()
            .h_full()
            .map(|slot| {
                if review_open {
                    slot.relative()
                        .flex_none()
                        .w(width)
                        .debug_selector(|| "review-slot".into())
                } else {
                    slot.absolute().top_0().right_0()
                }
            })
            .child(present_island(
                &self.review_presence,
                "review-panel",
                PanelEdge::Right,
                inspector.cached(StyleRefinement::default().size_full()),
                cx,
            ))
            .children(handle);
        Some(slot)
    }

    /// Lies in the gap between the islands, so it takes no room from them.
    fn render_review_handle(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let gap = IslandMetrics::current(cx).column_gap;
        deferred(
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(-(gap + ResizeHandle::GRAB_WIDTH) / 2.)
                .child(
                    ResizeHandle::between_columns("agents-review-resize-handle")
                        .debug_selector(|| "agents-review-resize-handle".into())
                        .on_drag(DraggedReviewPanel, |dragged, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| dragged.clone())
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|_, event: &MouseUpEvent, _, cx| {
                                if event.click_count == 2 {
                                    choose_share(None, cx);
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
    }

    pub(super) fn drag_review_edge(
        &mut self,
        event: &DragMoveEvent<DraggedReviewPanel>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gap = IslandMetrics::current(cx).column_gap;
        let room = event.bounds.size.width;
        let widest = room - gap - MIN_CONVERSATION_WIDTH;
        if widest < px(inspector::INSPECTOR_MIN_WIDTH) {
            return;
        }
        let width = (event.bounds.right() - event.event.position.x - gap / 2.)
            .clamp(px(inspector::INSPECTOR_MIN_WIDTH), widest);
        choose_share(Some(width / room), cx);
        cx.notify();
    }

    pub(super) fn toggle_review_expanded(&mut self, cx: &mut Context<Self>) {
        self.review_expanded = !self.review_expanded;
        cx.notify();
    }

    /// Tells the view how wide it is drawn, and draws it again when that changed.
    pub(super) fn measure_room(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let room = self.room.clone();
        let view = cx.weak_entity();
        let review_open = self.review_open;
        gpui::canvas(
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

#[cfg(test)]
mod tests;
