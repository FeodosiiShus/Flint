use crate::prelude::*;
use gpui::{Global, Point, point, transition};
use std::time::{Duration, Instant};

/// Whether the application lets surfaces move. It turns motion on once it follows the user's
/// motion preference; until then, as in the tests of single components, every surface appears
/// where it settles.
struct SurfaceMotionSwitch(bool);

impl Global for SurfaceMotionSwitch {}

pub fn enable_surface_motion(enabled: bool, cx: &mut App) {
    cx.set_global(SurfaceMotionSwitch(enabled));
}

/// Whether popups, dialogs and balloons move as they come and go right now.
pub fn surfaces_move(cx: &App) -> bool {
    cx.try_global::<SurfaceMotionSwitch>()
        .is_some_and(|switch| switch.0)
        && !cx.reduce_motion()
}

/// How a kind of surface comes and goes. Every presenter of a kind — the modal layer for dialogs
/// and pickers, context menus, notification balloons — takes the motion from here, so all
/// surfaces of one kind move alike and one place tunes them.
///
/// Surfaces only fade and travel a few pixels with a decelerating curve: Apple keeps motion brief
/// and purposeful and lets people act before it ends, so a surface takes input from its first
/// frame, and a dismissed one lets the mouse through while it fades out. Their layout and glass
/// never change while they move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMotion {
    pub enter: Duration,
    /// Zero removes the surface at once.
    pub exit: Duration,
    /// Where the surface starts, relative to where it settles.
    pub offset: Point<Pixels>,
}

impl SurfaceMotion {
    /// Menus open under the pointer many times an hour, and motion in an interaction that
    /// frequent only slows it down, so they fade in briefly and stay where they open.
    pub const MENU: Self = Self {
        enter: Duration::from_millis(80),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// Dialogs, palettes and pickers drop in a little from the title bar, like a macOS sheet, and
    /// fade out when they are dismissed.
    pub const DIALOG: Self = Self {
        enter: Duration::from_millis(120),
        exit: Duration::from_millis(80),
        offset: point(px(0.), px(-6.)),
    };

    /// Notification balloons slide in from the window edge they stack against.
    pub const BALLOON: Self = Self {
        enter: Duration::from_millis(160),
        exit: Duration::ZERO,
        offset: point(px(16.), px(0.)),
    };

    pub const TOOLTIP: Self = Self {
        enter: Duration::from_millis(80),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// `content` coming in with this motion. `id` must be new each time the surface opens, since
    /// the motion runs once per id.
    pub fn present(
        self,
        id: impl Into<ElementId>,
        content: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        self.present_when_ready(id, content, true, None, cx)
    }

    /// Like [`Self::present`], for a surface that may still be loading (`ready`, see
    /// [`ReadyGate`](crate::ReadyGate)) or already leaving (`leaving_since`): it appears with the
    /// whole motion from the frame its content is ready, and fades out from the moment it was
    /// dismissed.
    pub fn present_when_ready(
        self,
        id: impl Into<ElementId>,
        content: impl IntoElement,
        ready: bool,
        leaving_since: Option<Instant>,
        cx: &App,
    ) -> AnyElement {
        if !surfaces_move(cx) {
            return content.into_any_element();
        }
        transition(id, content)
            .enter(self.enter)
            .exit(self.exit)
            .offset(self.offset)
            .ready(ready)
            .leaving_since(leaving_since)
            .into_any_element()
    }
}
