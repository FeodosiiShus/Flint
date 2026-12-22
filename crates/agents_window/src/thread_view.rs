use std::{cell::Cell, rc::Rc};

use editor::Editor;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Element, ElementId, Entity, FocusHandle,
    Focusable, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString,
    Style, StyleRefinement, Subscription, WeakEntity, Window, point, px, relative, size,
};
use settings::{Settings as _, SettingsStore};
use theme_settings::ThemeSettings;
use ui::{GLASS_RADIUS_MEDIUM, IslandMetrics, prelude::*};
use workspace::AppState;

use crate::{
    SESSION_HEADER_HEIGHT, StopTurn, ToggleReview, composer_card,
    inspector::{self, Inspector, InspectorEvent},
    thread::{AgentThread, ThreadEntry, ThreadStatus},
    usage::UsageMonitor,
};

mod child_session_view;
mod code_blocks;
mod composer;
mod elicitation_card;
mod format;
mod image_paste;
mod kiro_panel;
mod kiro_tools;
mod links;
pub(crate) mod model_picker;
mod omp_panel;
mod omp_tools;
mod pulse;
mod session_controls;
mod suggestions;
mod timeline;
mod tool_body;

pub(crate) use code_blocks::{PreparedDiff, copyable, render_diff};
pub(crate) use composer::{composer_editor, paint_keywords};
#[cfg(test)]
pub(crate) use format::tool_label;
pub(crate) use format::{files_changed_label, line_counts, relative_path};

use composer::{ComposerArea, ComposerEvent};
use pulse::Pulses;
use timeline::{Timeline, TimelineEvent};

const TIMELINE_WIDTH: f32 = 1240.;
const JUMP_TO_LATEST_HEIGHT: f32 = 30.;
const JUMP_TO_LATEST_GAP: Pixels = px(8.);
/// How much of the conversation's height the composer and the cards above it may take, so that
/// some of the transcript always stays readable.
const COMPOSER_MAX_FRACTION: f32 = 0.7;
/// Room for the composer and its footer, which a low window must not cut.
const COMPOSER_MIN_MAX_HEIGHT: Pixels = px(240.);

/// The chat for one agent: what it did, what it asks, and the box to answer. It only places its
/// parts, which are views of their own, so that each is drawn again only for its own changes.
pub struct ThreadView {
    thread: Entity<AgentThread>,
    composer: Entity<Editor>,
    is_linked_worktree: bool,
    pub(crate) timeline: Entity<Timeline>,
    pub(crate) composer_area: Entity<ComposerArea>,
    layout: Rc<ConversationLayout>,
    pulses: Pulses,
    inspector: Option<Entity<Inspector>>,
    _inspector_events: Option<Subscription>,
    pub(crate) review_open: bool,
    focus_handle: FocusHandle,
    #[cfg(test)]
    renders: usize,
    _subscriptions: Vec<Subscription>,
}

impl ThreadView {
    pub fn new(
        thread: Entity<AgentThread>,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        usage: Entity<UsageMonitor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let layout = Rc::new(ConversationLayout::default());
        let pulses = Pulses::default();
        let timeline = cx.new(|cx| {
            Timeline::new(
                thread.clone(),
                layout.composer_height.clone(),
                pulses.clone(),
                cx,
            )
        });
        let composer_area = cx.new(|cx| {
            ComposerArea::new(
                thread.clone(),
                branch,
                is_linked_worktree,
                usage,
                layout.composer_max_height.clone(),
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &timeline,
                window,
                |this, _, event, window, cx| match event {
                    TimelineEvent::ShowChanges => this.show_panel(window, cx),
                },
            ),
            cx.subscribe_in(
                &composer_area,
                window,
                |this, _, event, window, cx| match event {
                    ComposerEvent::Sent => this.jump_to_latest(cx),
                    ComposerEvent::ShowChanges => this.show_panel(window, cx),
                    ComposerEvent::OpenTerminal => this.open_terminal(window, cx),
                },
            ),
            cx.observe(&composer_area, |this, _, cx| {
                this.layout.measured_for.set(None);
                cx.notify();
            }),
            cx.observe_global::<SettingsStore>(|this, cx| {
                this.layout.measured_for.set(None);
                cx.notify();
            }),
        ];
        Self {
            composer: composer_area.read(cx).composer().clone(),
            thread,
            is_linked_worktree,
            timeline,
            composer_area,
            layout,
            pulses,
            inspector: None,
            _inspector_events: None,
            review_open: false,
            focus_handle: cx.focus_handle(),
            #[cfg(test)]
            renders: 0,
            _subscriptions: subscriptions,
        }
    }

    #[cfg(test)]
    pub fn composer(&self) -> &Entity<Editor> {
        &self.composer
    }

    pub fn is_linked_worktree(&self) -> bool {
        self.is_linked_worktree
    }

    /// Draws again the parts that show a running clock.
    pub(crate) fn tick(&mut self, cx: &mut Context<Self>) {
        self.timeline.update(cx, |timeline, cx| timeline.tick(cx));
        self.composer_area
            .update(cx, |composer_area, cx| composer_area.tick(cx));
    }

    pub fn stop(&mut self, _: &StopTurn, _: &mut Window, cx: &mut Context<Self>) {
        let handled = self
            .composer_area
            .update(cx, |composer_area, cx| composer_area.stop(cx));
        if !handled {
            cx.propagate();
        }
    }

    pub fn toggle_review(&mut self, _: &ToggleReview, window: &mut Window, cx: &mut Context<Self>) {
        if self.review_open {
            self.review_open = false;
            cx.notify();
        } else {
            self.show_panel(window, cx);
        }
    }

    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        self.timeline
            .update(cx, |timeline, cx| timeline.follow_end(cx));
    }

    fn inspector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Inspector>> {
        if let Some(inspector) = &self.inspector {
            return Some(inspector.clone());
        }
        let app_state = AppState::try_global(cx)?;
        let directory = self.thread.read(cx).directory.clone();
        let thread = self.thread.clone();
        let inspector = cx.new(|cx| {
            Inspector::new(
                directory,
                thread,
                app_state.fs.clone(),
                Some(app_state.languages.clone()),
                window,
                cx,
            )
        });
        self._inspector_events = Some(cx.subscribe(
            &inspector,
            |_, _, event: &InspectorEvent, cx| match event {
                InspectorEvent::OpenInFlint(path) => {
                    links::open_paths(vec![path.clone()], cx).detach_and_log_err(cx);
                }
            },
        ));
        self.inspector = Some(inspector.clone());
        Some(inspector)
    }

    /// Shows the side panel with the changes, or the file tree when nothing
    /// changed yet.
    pub fn show_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
        }
        self.review_open = true;
        cx.notify();
    }

    /// Shows the side panel with the folder's files beside what it shows, or hides the files
    /// again.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            let hide = self.review_open && inspector.read(cx).is_tree_requested();
            inspector.update(cx, |inspector, cx| inspector.request_tree(!hide, cx));
            self.review_open = true;
            cx.notify();
        }
    }

    pub(crate) fn review_panel(&self) -> Option<&Entity<Inspector>> {
        self.inspector.as_ref().filter(|_| self.review_open)
    }

    pub fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.read(cx).open_terminal(cx);
        }
    }
}

impl Focusable for ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for ThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let conversation = Conversation {
            view: cx.weak_entity(),
            timeline: self.timeline.clone(),
            composer_area: self.composer_area.clone(),
            layout: self.layout.clone(),
            pulses: self.pulses.clone(),
        };
        let panel_width = inspector::panel_width(window.viewport_size().width);
        let review = self.review_panel().map(|inspector| {
            inspector.clone().cached(
                StyleRefinement::default()
                    .w(panel_width)
                    .h_full()
                    .flex_none(),
            )
        });
        h_flex()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::toggle_review))
            .size_full()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .overflow_hidden()
            .gap(IslandMetrics::current(cx).column_gap)
            .child(
                div()
                    .debug_selector(|| "thread-island".into())
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .h_full()
                    .child(ui::island(conversation, cx)),
            )
            .children(review)
    }
}

/// How the parts of the conversation were placed last.
#[derive(Default)]
struct ConversationLayout {
    /// How high the composer and its cards may get; the composer's view reads it.
    composer_max_height: Rc<Cell<Pixels>>,
    /// How high they are; the transcript ends that far above the bottom.
    composer_height: Rc<Cell<Pixels>>,
    /// What the composer's height was measured for, `None` once it may have changed.
    measured_for: Cell<Option<MeasuredFor>>,
}

/// Everything outside the composer's view that its height depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MeasuredFor {
    width: Pixels,
    max_height: Pixels,
    rem_size: Pixels,
    ui_font_size: Pixels,
    buffer_font_size: Pixels,
}

/// The transcript with the composer floating over its end. The composer is measured before the
/// transcript is placed, so both move in the same frame, and either is drawn again only when it
/// changed itself or its size did.
struct Conversation {
    view: WeakEntity<ThreadView>,
    timeline: Entity<Timeline>,
    composer_area: Entity<ComposerArea>,
    layout: Rc<ConversationLayout>,
    pulses: Pulses,
}

struct PlacedConversation {
    timeline: AnyElement,
    composer_area: AnyElement,
    jump_to_latest: Option<AnyElement>,
}

impl Conversation {
    /// The composer's element, laid out, and whether its height is another than before.
    fn lay_out_composer(
        &self,
        available: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> (AnyElement, bool) {
        let layout = &self.layout;
        let max_height = (available.height * COMPOSER_MAX_FRACTION)
            .max(COMPOSER_MIN_MAX_HEIGHT)
            .min(available.height);
        let settings = ThemeSettings::get_global(cx);
        let measured_for = MeasuredFor {
            width: available.width,
            max_height,
            rem_size: window.rem_size(),
            ui_font_size: settings.ui_font_size(cx),
            buffer_font_size: settings.buffer_font_size(cx),
        };
        let previous_height = layout.composer_height.get();
        if layout.measured_for.get() == Some(measured_for) {
            let mut composer_area = self
                .composer_area
                .clone()
                .cached(
                    StyleRefinement::default()
                        .w(available.width)
                        .h(previous_height),
                )
                .into_any_element();
            composer_area.layout_as_root(available.map(AvailableSpace::Definite), window, cx);
            return (composer_area, false);
        }
        layout.composer_max_height.set(max_height);
        let mut composer_area = self.composer_area.clone().into_any_element();
        let height = composer_area
            .layout_as_root(
                size(
                    AvailableSpace::Definite(available.width),
                    AvailableSpace::MinContent,
                ),
                window,
                cx,
            )
            .height;
        layout.composer_height.set(height);
        layout.measured_for.set(Some(measured_for));
        (composer_area, height != previous_height)
    }

    fn render_jump_to_latest(&self, cx: &App) -> AnyElement {
        let view = self.view.clone();
        composer_card(cx)
            .debug_selector(|| "thread-jump-to-latest".into())
            .w_auto()
            .rounded(GLASS_RADIUS_MEDIUM)
            .h(px(JUMP_TO_LATEST_HEIGHT))
            .justify_center()
            .px_1()
            .child(
                Button::new("jump-to-latest", "Jump to latest")
                    .label_size(LabelSize::Small)
                    .start_icon(Icon::new(IconName::ArrowDown).size(IconSize::Small))
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| view.jump_to_latest(cx)).ok();
                    }),
            )
            .into_any_element()
    }
}

impl IntoElement for Conversation {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Conversation {
    type RequestLayoutState = ();
    type PrepaintState = PlacedConversation;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PlacedConversation {
        let header_height = px(SESSION_HEADER_HEIGHT);
        let available = size(
            bounds.size.width,
            (bounds.size.height - header_height).max(px(0.)),
        );
        let (mut composer_area, composer_resized) = self.lay_out_composer(available, window, cx);
        let composer_top = bounds.bottom() - self.layout.composer_height.get();

        let mut timeline = if composer_resized {
            div()
                .size_full()
                .child(self.timeline.clone())
                .into_any_element()
        } else {
            self.timeline
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        };
        timeline.layout_as_root(available.map(AvailableSpace::Definite), window, cx);
        timeline.prepaint_at(
            point(bounds.left(), bounds.top() + header_height),
            window,
            cx,
        );

        let jump_to_latest = self.timeline.read(cx).is_scrolled_back().then(|| {
            let mut jump_to_latest = self.render_jump_to_latest(cx);
            let size = jump_to_latest.layout_as_root(AvailableSpace::min_size(), window, cx);
            jump_to_latest.prepaint_at(
                point(
                    bounds.center().x - size.width / 2.,
                    composer_top - JUMP_TO_LATEST_GAP - size.height,
                ),
                window,
                cx,
            );
            jump_to_latest
        });
        composer_area.prepaint_at(point(bounds.left(), composer_top), window, cx);
        PlacedConversation {
            timeline,
            composer_area,
            jump_to_latest,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        placed: &mut PlacedConversation,
        window: &mut Window,
        cx: &mut App,
    ) {
        placed.timeline.paint(window, cx);
        self.pulses.paint(self.view.entity_id(), window, cx);
        placed.composer_area.paint(window, cx);
        if let Some(jump_to_latest) = &mut placed.jump_to_latest {
            jump_to_latest.paint(window, cx);
        }
    }
}

/// Whether a clock in this thread needs a new frame.
pub(crate) fn needs_ticks(thread: &AgentThread) -> bool {
    matches!(thread.status, ThreadStatus::Working { .. })
        || thread.children.any_running()
        || thread
            .entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }))
}

#[cfg(test)]
mod composer_tests;
