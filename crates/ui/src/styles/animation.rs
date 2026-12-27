use crate::prelude::*;
use gpui::{
    AnimationExt as _, Global, Point, Size, SpringAnimation, SpringConfig, Task, Transition,
    TransitionProgress, canvas, deferred, point, transition,
};
use std::{cell::Cell, rc::Rc, time::Duration};
use web_time::Instant;

/// Whether the application lets surfaces move. It turns motion on once it follows the user's
/// motion preference; until then, as in the tests of single components, every surface appears
/// where it settles.
struct SurfaceMotionSwitch(bool);

impl Global for SurfaceMotionSwitch {}

pub fn enable_surface_motion(enabled: bool, cx: &mut App) {
    cx.set_global(SurfaceMotionSwitch(enabled));
}

/// Whether surfaces move as they come and go right now.
pub fn surfaces_move(cx: &App) -> bool {
    cx.try_global::<SurfaceMotionSwitch>()
        .is_some_and(|switch| switch.0)
        && !cx.reduce_motion()
}

/// Asserts that the surface just opened fades in from nothing, that
/// `while_entering` can use it meanwhile.
#[cfg(any(test, feature = "test-support"))]
pub fn assert_fades_in(
    cx: &mut gpui::VisualTestContext,
    while_entering: impl FnOnce(&mut gpui::VisualTestContext),
) {
    // How much of the window is painted: a surface that fades in adds its fills bit by bit.
    fn ink(cx: &mut gpui::VisualTestContext) -> f32 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let fills: f32 = window
                .painted_quads()
                .iter()
                .filter_map(|quad| quad.background.as_solid())
                .map(|color| color.a)
                .sum();
            let glass: f32 = window
                .painted_backdrops()
                .iter()
                .map(|backdrop| backdrop.opacity)
                .sum();
            fills + glass
        })
    }
    let entering = ink(cx);
    while_entering(cx);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    let settled = ink(cx);
    assert!(
        settled - entering > 0.5,
        "it does not pop in: {entering} then {settled}"
    );
}

#[cfg(any(test, feature = "test-support"))]
fn next_frame(cx: &mut gpui::VisualTestContext) -> usize {
    let requested = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    requested
}

/// Asserts that the window asks for no more frames.
#[cfg(any(test, feature = "test-support"))]
pub fn assert_stands_still(cx: &mut gpui::VisualTestContext) {
    next_frame(cx);
    assert_eq!(next_frame(cx), 0, "it stands still");
}

#[cfg(any(test, feature = "test-support"))]
pub fn let_real_time_animations_finish(cx: &mut gpui::VisualTestContext) {
    const LONGEST_ANIMATION: Duration = Duration::from_secs(2);
    let started = Instant::now();
    while next_frame(cx) != 0 {
        assert!(
            started.elapsed() < LONGEST_ANIMATION,
            "the animations finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// How long the background of a toggle button takes to follow the selection.
pub const CONTROL_TRANSITION: Duration = Duration::from_millis(80);

/// Fades the background of a control as it changes, while surfaces move.
pub fn transition_control<E: StatefulInteractiveElement>(element: E, cx: &App) -> E {
    if surfaces_move(cx) {
        element.transition_background(CONTROL_TRANSITION)
    } else {
        element
    }
}

/// How long a background takes to appear under the pointer.
const HOVER_FADE: Duration = Duration::from_millis(90);

/// Fades in the hover backgrounds inside `element`, while surfaces move. Only for places whose
/// frames redraw no editor, terminal or conversation.
pub fn fade_hover<E: InteractiveElement>(element: E, cx: &App) -> E {
    if surfaces_move(cx) {
        element.fade_hover_within(HOVER_FADE)
    } else {
        element
    }
}

/// Draws the parts of `container` at how far a toggle is on, from 0 to 1. A toggle that changes
/// gets there over about 110 ms; one that just appeared is there already.
pub fn toggle_motion<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    on: bool,
    container: E,
    draw: impl FnOnce(E, f32) -> E + 'static,
    cx: &App,
) -> AnyElement {
    let target = if on { 1. } else { 0. };
    if !surfaces_move(cx) {
        return draw(container, target).into_any_element();
    }
    // Critically damped, within a hundredth of the target after 110 ms.
    let spring = SpringAnimation::new(SpringConfig::new(3700., 122., 1.))
        .to(target)
        .with_epsilon(0.01);
    container
        .with_spring(id, spring, move |container, position| {
            draw(container, position.clamp(0., 1.))
        })
        .into_any_element()
}

/// Asserts that what is under `position` fades in under the pointer, and that the fade adds no
/// draws of what `draws` counts: whatever is expensive to draw.
#[cfg(any(test, feature = "test-support"))]
pub fn assert_hover_fades_in(
    cx: &mut gpui::VisualTestContext,
    position: Point<Pixels>,
    draws: impl Fn(&mut gpui::VisualTestContext) -> usize,
) {
    let next_frame = |cx: &mut gpui::VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.run_until_parked();
        let requested = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        requested
    };
    // Points at `position` from outside the window and counts what follows.
    let point_at_it = |cx: &mut gpui::VisualTestContext, fades: bool| {
        cx.simulate_mouse_move(
            gpui::point(px(-10.), px(-10.)),
            None,
            gpui::Modifiers::none(),
        );
        cx.update(|window, cx| {
            enable_surface_motion(fades, cx);
            window.refresh();
        });
        // Scrollbars fade on the real clock, so give it the time they take.
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(25));
            next_frame(cx);
        }
        let draws_before = draws(cx);
        cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
        let first = next_frame(cx);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(25));
            next_frame(cx);
        }
        let last = next_frame(cx);
        (draws(cx) - draws_before, first, last)
    };
    // What the window still has under way from before is not part of the fade.
    for _ in 0..50 {
        cx.executor().advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(30));
        next_frame(cx);
    }
    let (draws_without, idle_frames, _) = point_at_it(cx, false);
    let (draws_with, first_frames, last_frames) = point_at_it(cx, true);
    assert!(first_frames > idle_frames, "the highlight pops in");
    assert_eq!(draws_with, draws_without, "the frames of the fade draw it");
    assert_eq!(last_frames, idle_frames, "it stands still");
}

/// How a kind of surface comes and goes. Every presenter of a kind — the modal layer for dialogs
/// and pickers, context menus, docks, notification balloons — takes the motion from here, so all
/// surfaces of one kind move alike and one place tunes them.
///
/// Surfaces only fade and travel a few pixels on the spring the smooth caret follows: Apple keeps
/// motion brief and purposeful and lets people act before it ends, so a surface takes input from
/// its first frame, and a dismissed one lets the mouse through while it fades out. The window is
/// laid out in its final form from the first frame on; a width that grew over several frames would
/// wrap the text of the editor again in each of them.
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
    /// frequent only slows it down, so they fade in briefly, stay where they open and close at
    /// once.
    pub const MENU: Self = Self {
        enter: Duration::from_millis(80),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// Dialogs, palettes and pickers drop in a little from the title bar, like a macOS sheet, and
    /// fade out when they are dismissed.
    pub const DIALOG: Self = Self {
        enter: Duration::from_millis(130),
        exit: Duration::from_millis(100),
        offset: point(px(0.), px(-6.)),
    };

    /// Notification balloons, toasts and background task pills slide in from the window edge they
    /// stack against.
    pub const BALLOON: Self = Self {
        enter: Duration::from_millis(130),
        exit: Duration::from_millis(100),
        offset: point(px(16.), px(0.)),
    };

    pub const TOOLTIP: Self = Self {
        enter: Duration::from_millis(100),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// Other content in a panel that stays where it is, such as the next tool window of a dock.
    pub const CONTENT: Self = Self {
        enter: Duration::from_millis(100),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// Cards that join a view above its composer or in its flow: plans, permission requests,
    /// forms, the panels of a harness.
    pub const INLINE_CARD: Self = Self {
        enter: Duration::from_millis(120),
        exit: Duration::from_millis(80),
        offset: point(px(0.), px(4.)),
    };

    /// A row that joins a list on screen. Rows below it already moved to make room, so it only
    /// fades in.
    pub const ROW: Self = Self {
        enter: Duration::from_millis(120),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// The focused outline of a text field, see [`field_focus_ring`].
    pub const FIELD_FOCUS: Self = Self {
        enter: Duration::from_millis(90),
        exit: Duration::ZERO,
        offset: point(px(0.), px(0.)),
    };

    /// The search and replace rows, which drop a little into place. They close at once, and the
    /// room they take is theirs from the first frame on.
    pub const SEARCH_ROW: Self = Self {
        enter: Duration::from_millis(100),
        exit: Duration::ZERO,
        offset: point(px(0.), px(-4.)),
    };

    /// Tool windows, sidebars and inspectors, which come in from the edge they sit at.
    pub const fn side_panel(edge: PanelEdge) -> Self {
        const TRAVEL: Pixels = px(12.);
        const BACK: Pixels = px(-12.);
        Self {
            enter: Duration::from_millis(130),
            exit: Duration::from_millis(100),
            offset: match edge {
                PanelEdge::Left => point(BACK, px(0.)),
                PanelEdge::Right => point(TRAVEL, px(0.)),
                PanelEdge::Bottom => point(px(0.), TRAVEL),
            },
        }
    }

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
        self.transition(id, content)
            .ready(ready)
            .leaving_since(leaving_since)
            .into_any_element()
    }

    fn transition(self, id: impl Into<ElementId>, content: impl IntoElement) -> Transition {
        transition(id, content)
            .enter(self.enter)
            .exit(self.exit)
            .offset(self.offset)
    }
}

/// The window edge a side panel sits at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelEdge {
    Left,
    Right,
    Bottom,
}

/// Whether a surface is on screen, and whether it is on its way out. The view that presents a
/// surface owns one and asks it two questions: [`Self::is_shown`] for everything that depends on
/// the surface being open, which changes at once, and [`Self::is_mounted`] for whether to draw it,
/// which stays true while the surface fades out.
///
/// ```ignore
/// if self.presence.is_shown() { self.presence.hide(MOTION, cx) } else { self.presence.show() }
/// // ... and in `render`:
/// .when(self.presence.is_mounted(), |this| {
///     this.child(self.presence.present("inspector", MOTION, true, self.render_inspector(cx), cx))
/// })
/// ```
#[derive(Default)]
pub struct SurfacePresence {
    /// Tells this showing of the surface from earlier ones, so each comes in with its own motion.
    presentation: usize,
    shown: bool,
    synced: bool,
    /// Whether the current showing skips the way in.
    enters_at_once: bool,
    progress: TransitionProgress,
    leaving_since: Rc<Cell<Option<Instant>>>,
    removal: Option<Task<()>>,
    /// The size [`Self::present_side_panel`] last drew the panel at.
    size: Rc<Cell<Size<Pixels>>>,
}

impl SurfacePresence {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows the surface with its motion. One that still fades out comes back from where it is.
    pub fn show(&mut self) {
        if self.shown {
            return;
        }
        self.removal = None;
        if self.leaving_since.take().is_none() {
            self.presentation += 1;
            self.progress = TransitionProgress::default();
        }
        self.enters_at_once = false;
        self.shown = true;
    }

    /// Shows the surface where it settles, for one the user did not ask for just now, such as a
    /// panel restored with its window.
    pub fn show_at_once(&mut self) {
        if self.shown {
            return;
        }
        self.show();
        self.enters_at_once = true;
    }

    /// Takes the surface away. It stays mounted while it fades out, and the view is drawn again
    /// once it is gone.
    pub fn hide<V: 'static>(&mut self, motion: SurfaceMotion, cx: &mut Context<V>) {
        if !self.shown {
            return;
        }
        self.shown = false;
        cx.notify();
        if motion.exit.is_zero() || !surfaces_move(cx) {
            return;
        }
        self.leaving_since.set(Some(cx.background_executor().now()));
        let leaving_since = self.leaving_since.clone();
        self.removal = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(motion.exit).await;
            leaving_since.set(None);
            view.update(cx, |_, cx| cx.notify()).ok();
        }));
    }

    /// Brings the surface in line with `shown`, for a view that keeps whether it is open in state
    /// of its own and calls this each time it is drawn. What the view shows the first time is
    /// there at once.
    pub fn sync<V: 'static>(&mut self, shown: bool, motion: SurfaceMotion, cx: &mut Context<V>) {
        let was_synced = std::mem::replace(&mut self.synced, true);
        match (shown, was_synced) {
            (true, true) => self.show(),
            (true, false) => self.show_at_once(),
            (false, _) => self.hide(motion, cx),
        }
    }

    /// Like [`Self::sync`], for a surface that closes at once: it never asks for a frame.
    pub fn follow(&mut self, shown: bool) {
        let was_synced = std::mem::replace(&mut self.synced, true);
        if !shown {
            self.hide_at_once();
        } else if was_synced {
            self.show();
        } else {
            self.show_at_once();
        }
    }

    /// Takes the surface away without motion, such as when what it draws is gone.
    pub fn hide_at_once(&mut self) {
        self.shown = false;
        self.removal = None;
        self.leaving_since.set(None);
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving_since.get().is_some()
    }

    pub fn is_mounted(&self) -> bool {
        self.shown || self.is_leaving()
    }

    /// `content` as far as it has come or gone. While `ready` is false nothing of it is drawn yet,
    /// see [`ReadyGate`](crate::ReadyGate).
    pub fn present(
        &self,
        id: &'static str,
        motion: SurfaceMotion,
        ready: bool,
        content: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        if !surfaces_move(cx) {
            return content.into_any_element();
        }
        let motion = if self.enters_at_once {
            SurfaceMotion {
                enter: Duration::ZERO,
                ..motion
            }
        } else {
            motion
        };
        motion
            .transition((id, self.presentation), content)
            .progress(&self.progress)
            .ready(ready)
            .leaving_since(self.leaving_since.get())
            .into_any_element()
    }

    /// `content` as a panel beside the main content, with [`SurfaceMotion::side_panel`].
    ///
    /// The caller gives the slot this fills its size while [`Self::is_shown`], and none afterwards,
    /// so the main content is laid out once, in the frame the panel is opened or closed. A closed
    /// panel fades out over the main content, at the size it had.
    pub fn present_side_panel(
        &self,
        id: &'static str,
        edge: PanelEdge,
        content: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        let motion = SurfaceMotion::side_panel(edge);
        let slot = div().relative().size_full();
        if self.is_shown() {
            let size = self.size.clone();
            return slot
                .child(self.present(id, motion, true, div().size_full().child(content), cx))
                .child(
                    canvas(move |bounds, _, _| size.set(bounds.size), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .into_any_element();
        }
        if !self.is_leaving() {
            return slot.into_any_element();
        }
        let Size { width, height } = self.size.get();
        slot.child(deferred(
            div()
                .absolute()
                .map(|this| match edge {
                    PanelEdge::Left => this.top_0().left_0(),
                    PanelEdge::Right => this.top_0().right_0(),
                    PanelEdge::Bottom => this.bottom_0().left_0(),
                })
                .w(width)
                .h(height)
                .child(self.present(id, motion, true, div().size_full().child(content), cx)),
        ))
        .into_any_element()
    }
}

/// The outline of a focused text field: `resting` with the focused color fading in over it. The
/// field must be `relative`, give its own border no color and draw this only while it has the
/// focus. GPUI paints a border over the element's children, so the field's own would hide it.
pub fn field_focus_ring(
    id: impl Into<ElementId>,
    corner_radius: Pixels,
    resting: gpui::Hsla,
    cx: &App,
) -> Div {
    let outline = |color| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(corner_radius)
            .border_1()
            .border_color(color)
    };
    let focused = outline(cx.theme().colors().border_focused);
    // Siblings, since the resting outline's border would hide a child of its own.
    div()
        .absolute()
        .top(px(-1.))
        .right(px(-1.))
        .bottom(px(-1.))
        .left(px(-1.))
        .child(outline(resting))
        .child(SurfaceMotion::FIELD_FOCUS.present(id, focused, cx))
}

/// Asserts that the 1 px outlines in `color` of what just appeared fade in, and that no frame is
/// asked for once they stand.
#[cfg(any(test, feature = "test-support"))]
pub fn assert_outline_fades_in(cx: &mut gpui::VisualTestContext, color: gpui::Hsla) {
    assert_outline_does_not_pop_in(cx, color);
    assert_stands_still(cx);
}

#[cfg(any(test, feature = "test-support"))]
pub fn assert_outline_fades_in_among_real_time_animations(
    cx: &mut gpui::VisualTestContext,
    color: gpui::Hsla,
) {
    assert_outline_does_not_pop_in(cx, color);
    let_real_time_animations_finish(cx);
    assert_stands_still(cx);
}

#[cfg(any(test, feature = "test-support"))]
fn assert_outline_does_not_pop_in(cx: &mut gpui::VisualTestContext, color: gpui::Hsla) {
    fn alpha(cx: &mut gpui::VisualTestContext, color: gpui::Hsla) -> f32 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let quads = window.painted_quads();
            let border_alpha: f32 = quads
                .iter()
                .enumerate()
                .filter(|(index, quad)| {
                    let border = quad.border_color;
                    let covered = quads.iter().skip(index + 1).any(|above| {
                        above.bounds == quad.bounds
                            && above.border_widths.top.0 > 0.
                            && above.border_color.a > 0.
                    });
                    !covered
                        && quad.border_widths.top.0 > 0.
                        && (border.h, border.s, border.l) == (color.h, color.s, color.l)
                })
                .map(|(_, quad)| quad.border_color.a)
                .sum();
            let shadows = window.painted_shadows();
            let shadow_alpha: f32 = shadows
                .iter()
                .enumerate()
                .filter(|(index, shadow)| {
                    let shadow_color = shadow.color;
                    let covered = shadows.iter().skip(index + 1).any(|above| {
                        above.bounds == shadow.bounds && above.inset > 0 && above.color.a > 0.
                    });
                    !covered
                        && shadow.inset > 0
                        && (shadow_color.h, shadow_color.s, shadow_color.l)
                            == (color.h, color.s, color.l)
                })
                .map(|(_, shadow)| shadow.color.a)
                .sum();
            border_alpha + shadow_alpha
        })
    }

    let entering = alpha(cx, color);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    let settled = alpha(cx, color);
    assert!(
        settled - entering > color.a * 0.5,
        "it does not pop in: {entering} then {settled}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    const MOTION: SurfaceMotion = SurfaceMotion::side_panel(PanelEdge::Left);

    struct Host {
        presence: SurfacePresence,
        covered: bool,
    }

    struct SidePanelHost {
        presence: SurfacePresence,
        edge: PanelEdge,
    }

    impl Render for SidePanelHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let extent = if self.presence.is_shown() {
                px(60.)
            } else {
                px(0.)
            };
            let panel = div()
                .flex_none()
                .map(|this| match self.edge {
                    PanelEdge::Left | PanelEdge::Right => this.h_full().w(extent),
                    PanelEdge::Bottom => this.w_full().h(extent),
                })
                .child(
                    self.presence.present_side_panel(
                        "panel",
                        self.edge,
                        div()
                            .debug_selector(|| "panel".into())
                            .size_full()
                            .bg(gpui::red()),
                        cx,
                    ),
                );
            let content = div().debug_selector(|| "content".into()).flex_1();
            div().size_full().flex().map(|this| match self.edge {
                PanelEdge::Left => this.child(panel).child(content),
                PanelEdge::Right => this.child(content).child(panel),
                PanelEdge::Bottom => this.flex_col().child(content).child(panel),
            })
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let drawn = self.presence.is_mounted() && !self.covered;
            div().size_full().when(drawn, |this| {
                this.child(self.presence.present(
                    "panel",
                    MOTION,
                    true,
                    div().size(px(40.)).bg(gpui::red()),
                    cx,
                ))
            })
        }
    }

    fn host(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(|cx| enable_surface_motion(true, cx));
        cx.add_window_view(|_, _| Host {
            presence: SurfacePresence::new(),
            covered: false,
        })
    }

    /// The left edge and the opacity of the panel as painted.
    fn painted(cx: &mut VisualTestContext) -> Option<(f32, f32)> {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            window.painted_quads().into_iter().find_map(|quad| {
                let color = quad.background.as_solid()?;
                (color.s > 0.5 && color.a > 0.).then_some((quad.bounds.origin.x.0 / scale, color.a))
            })
        })
    }

    fn update(
        host: &Entity<Host>,
        cx: &mut VisualTestContext,
        change: impl FnOnce(&mut Host, &mut Context<Host>),
    ) {
        host.update(cx, |host, cx| {
            change(host, cx);
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn wait(milliseconds: u64, cx: &mut VisualTestContext) {
        cx.executor()
            .advance_clock(Duration::from_millis(milliseconds));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_surface_comes_in_and_goes_with_its_motion(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        assert_eq!(painted(cx), None);

        update(&host, cx, |host, _| host.presence.show());
        wait(40, cx);
        let (left, opacity) = painted(cx).expect("the panel comes in");
        assert!(
            left < 0. && opacity < 1.,
            "from its edge: {left}, {opacity}"
        );
        wait(200, cx);
        assert_eq!(painted(cx), Some((0., 1.)));

        update(&host, cx, |host, cx| host.presence.hide(MOTION, cx));
        host.read_with(cx, |host, _| {
            assert!(!host.presence.is_shown(), "it is closed at once");
            assert!(host.presence.is_mounted(), "and still drawn");
        });
        wait(30, cx);
        let (left, opacity) = painted(cx).expect("the panel fades out");
        assert!(left == 0. && opacity < 1., "in place: {left}, {opacity}");
        wait(100, cx);
        assert_eq!(painted(cx), None);
        assert!(!host.read_with(cx, |host, _| host.presence.is_mounted()));
    }

    #[gpui::test]
    fn a_surface_called_back_does_not_start_over(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        update(&host, cx, |host, _| host.presence.show());
        wait(300, cx);
        painted(cx);
        update(&host, cx, |host, cx| host.presence.hide(MOTION, cx));
        wait(25, cx);
        let (_, leaving) = painted(cx).expect("the panel fades out");

        update(&host, cx, |host, _| host.presence.show());
        let (left, returning) = painted(cx).expect("the panel is still there");
        assert!(
            left == 0. && returning >= leaving,
            "it continues from {leaving}, not from nothing: {returning} at {left}"
        );
        wait(300, cx);
        assert_eq!(
            painted(cx),
            Some((0., 1.)),
            "the removal it was called back from does not take it away"
        );
    }

    #[gpui::test]
    fn a_restored_surface_is_there_at_once_and_still_fades_out(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        update(&host, cx, |host, _| host.presence.show_at_once());
        assert_eq!(painted(cx), Some((0., 1.)));

        update(&host, cx, |host, cx| host.presence.hide(MOTION, cx));
        wait(30, cx);
        assert!(painted(cx).is_some_and(|(_, opacity)| opacity < 1.));

        wait(200, cx);
        update(&host, cx, |host, _| host.presence.show());
        assert!(
            painted(cx).is_none_or(|(_, opacity)| opacity < 0.1),
            "the next time the user opens it, it moves"
        );
    }

    #[gpui::test]
    fn a_restored_surface_called_back_does_not_jump(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        update(&host, cx, |host, _| host.presence.show_at_once());
        assert_eq!(painted(cx), Some((0., 1.)));
        update(&host, cx, |host, cx| host.presence.hide(MOTION, cx));
        wait(40, cx);
        let (_, leaving) = painted(cx).expect("the panel fades out");
        assert!(leaving < 0.9, "partly gone: {leaving}");

        update(&host, cx, |host, _| host.presence.show());
        painted(cx);
        wait(8, cx);
        let (_, returning) = painted(cx).expect("the panel comes back");
        assert!(
            returning >= leaving && returning < 1.,
            "it continues from {leaving}: {returning}"
        );
        wait(300, cx);
        assert_eq!(painted(cx), Some((0., 1.)));
    }

    #[gpui::test]
    fn a_surface_that_was_covered_does_not_come_in_again(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        update(&host, cx, |host, _| host.presence.show());
        wait(300, cx);
        assert_eq!(painted(cx), Some((0., 1.)));

        update(&host, cx, |host, _| host.covered = true);
        assert_eq!(painted(cx), None);
        update(&host, cx, |host, _| host.covered = false);
        assert_eq!(painted(cx), Some((0., 1.)));
    }

    #[gpui::test]
    fn a_side_panel_gives_its_room_back_at_once_and_fades_over_it(cx: &mut TestAppContext) {
        cx.update(|cx| enable_surface_motion(true, cx));
        let (host, cx) = cx.add_window_view(|_, _| SidePanelHost {
            presence: SurfacePresence::new(),
            edge: PanelEdge::Left,
        });
        for edge in [PanelEdge::Left, PanelEdge::Right, PanelEdge::Bottom] {
            host.update(cx, |host, cx| {
                host.edge = edge;
                host.presence.show();
                cx.notify();
            });
            wait(300, cx);
            painted(cx);
            let panel = cx.debug_bounds("panel").expect("the panel is open");
            let content = cx.debug_bounds("content").expect("the content is drawn");

            host.update(cx, |host, cx| {
                host.presence.hide(SurfaceMotion::side_panel(edge), cx)
            });
            wait(30, cx);
            assert!(painted(cx).is_some_and(|(_, opacity)| opacity < 1.));
            assert_eq!(
                cx.debug_bounds("panel"),
                Some(panel),
                "{edge:?}: it fades where it was"
            );
            let widened = cx.debug_bounds("content").expect("the content is drawn");
            assert!(
                widened.size.width > content.size.width
                    || widened.size.height > content.size.height,
                "{edge:?}: the content takes the room: {content:?} then {widened:?}"
            );
            wait(200, cx);
            painted(cx);
            assert_eq!(cx.debug_bounds("panel"), None);
            assert_eq!(cx.debug_bounds("content"), Some(widened));
        }
    }

    #[gpui::test]
    fn without_motion_a_surface_leaves_at_once(cx: &mut TestAppContext) {
        let (host, cx) = host(cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        update(&host, cx, |host, _| host.presence.show());
        assert_eq!(painted(cx), Some((0., 1.)));
        update(&host, cx, |host, cx| host.presence.hide(MOTION, cx));
        assert_eq!(painted(cx), None);
        assert!(!host.read_with(cx, |host, _| host.presence.is_mounted()));
    }
}
