use std::{cell::Cell, rc::Rc};

use agent_client_protocol_schema::v1::PermissionOptionKind;
use editor::Editor;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, DismissEvent, Element, ElementId, Entity,
    FocusHandle, Focusable, GlobalElementId, InspectorElementId, IntoElement, KeyDownEvent,
    LayoutId, Pixels, SharedString, Style, StyleRefinement, Subscription, Task, WeakEntity, Window,
    actions, canvas, point, px, relative, size,
};
use settings::{Settings as _, SettingsStore};
use theme_settings::ThemeSettings;
use ui::{IslandMetrics, PanelEdge, SurfaceMotion, SurfacePresence, prelude::*};
use workspace::AppState;

use crate::{
    StopTurn, ToggleReview, floating_card,
    inspector::{self, Folder, Inspector, InspectorEvent},
    open_in_editor,
    thread::{AgentThread, ThreadEntry, ThreadStatus},
    usage::UsageMonitor,
};

mod activity_bar;
pub(crate) mod attachments;
mod child_session_view;
mod code_blocks;
pub(crate) mod composer;
mod elicitation_card;
mod file_cards;
mod find;
mod format;
mod kiro_panel;
mod kiro_tools;
mod links;
mod model_hub;
pub(crate) mod model_picker;
mod omp_panel;
mod omp_tools;
mod permission_prompts;
mod pictures;
mod prompt_history;
mod pulse;
mod row_menu;
mod session_controls;
mod steps;
mod suggestions;
pub(crate) use suggestions::{Completes, Completion, EarlyKey};
#[cfg(test)]
pub(crate) use suggestions::{MENTION_SEARCH_DELAY, Suggestion};
mod timeline;
mod tool_body;
mod tool_card;
mod turn;

pub(crate) use code_blocks::{PreparedDiff, copyable, render_diff};
pub(crate) use composer::paint_keywords;
#[cfg(test)]
pub(crate) use format::tool_label;
pub(crate) use format::{
    KnownCounts, change_name, files_changed_label, line_counts, relative_path, sum_of_counts,
};

use child_session_view::SubagentClocks;
use composer::{ComposerArea, ComposerEvent};
use find::FindBar;
use permission_prompts::{AllowAlways, AllowOnce, PermissionPrompts, RejectOnce};
use pulse::Pulses;
use timeline::{Timeline, TimelineEvent};

actions!(
    agents_window,
    [
        /// Scrolls the transcript up by a page.
        ScrollPageUp,
        /// Scrolls the transcript down by a page.
        ScrollPageDown,
        /// Scrolls the transcript up by a few lines.
        ScrollLineUp,
        /// Scrolls the transcript down by a few lines.
        ScrollLineDown,
        /// Scrolls to the start of the transcript.
        ScrollToTop,
        /// Scrolls to the end of the transcript and stays there as it grows.
        ScrollToBottom,
        /// Scrolls to the previous message you sent.
        ScrollToPreviousPrompt,
        /// Scrolls to the next message you sent.
        ScrollToNextPrompt,
        PickOption1,
        PickOption2,
        PickOption3,
        PickOption4,
        PickOption5,
        PickOption6,
        PickOption7,
        PickOption8,
        PickOption9,
        AltPickOption1,
        AltPickOption2,
        AltPickOption3,
        AltPickOption4,
        AltPickOption5,
        AltPickOption6,
        AltPickOption7,
        AltPickOption8,
        AltPickOption9,
        DismissElicitation,
        /// Finds text in the conversation.
        FindInConversation,
        /// Goes to the next match in the conversation.
        FindNextMatch,
        /// Goes to the previous match in the conversation.
        FindPreviousMatch,
    ]
);

/// How far a line key scrolls.
const SCROLLED_LINES: f32 = 3.;

const JUMP_TO_LATEST_HEIGHT: f32 = 30.;
const JUMP_TO_LATEST_GAP: Pixels = px(8.);
const MIN_CONVERSATION_WIDTH: Pixels = px(360.);
/// How much of the conversation's height the composer and the cards above it may take, so that
/// some of the transcript always stays readable.
const COMPOSER_MAX_FRACTION: f32 = 0.7;
/// Room for the composer and its footer, which a low window must not cut.
const COMPOSER_MIN_MAX_HEIGHT: Pixels = px(240.);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TextMetrics {
    rem_size: Pixels,
    ui_font_size: Pixels,
    buffer_font_size: Pixels,
}

impl TextMetrics {
    pub(crate) fn current(window: &Window, cx: &App) -> Self {
        let settings = ThemeSettings::get_global(cx);
        Self {
            rem_size: window.rem_size(),
            ui_font_size: settings.ui_font_size(cx),
            buffer_font_size: settings.buffer_font_size(cx),
        }
    }
}

/// `element` under a name tests find it by, for controls that have none of their own.
pub(crate) fn named(selector: impl Into<String>, element: impl IntoElement) -> Div {
    let selector = selector.into();
    div()
        .flex_none()
        .debug_selector(move || selector)
        .child(element)
}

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
        ui::island(presence.present_side_panel(id, edge, content, cx), cx).into_any_element()
    } else {
        presence.present_side_panel(id, edge, ui::island(content, cx), cx)
    }
}

/// The chat for one agent: what it did, what it asks, and the box to answer. It only places its
/// parts, which are views of their own, so that each is drawn again only for its own changes.
pub struct ThreadView {
    thread: Entity<AgentThread>,
    composer: Entity<Editor>,
    is_linked_worktree: bool,
    pub(crate) timeline: Entity<Timeline>,
    pub(crate) composer_area: Entity<ComposerArea>,
    permission_prompts: Entity<PermissionPrompts>,
    layout: Rc<ConversationLayout>,
    pulses: Pulses,
    inspector: Option<Entity<Inspector>>,
    /// The session's folder, read before the panel is opened for the first time, so that its tree
    /// does not come up empty.
    folder: Option<Folder>,
    _read_folder: Task<()>,
    _inspector_events: Option<Subscription>,
    pub(crate) review_open: bool,
    review_presence: SurfacePresence,
    room: Rc<Cell<Pixels>>,
    conversation_covered: bool,
    focus_handle: FocusHandle,
    /// Takes the focus from the composer when the transcript is clicked, so that keys scroll it.
    transcript_focus: FocusHandle,
    find: Option<Entity<FindBar>>,
    find_return_focus: Option<FocusHandle>,
    _find_subscription: Option<Subscription>,
    #[cfg(test)]
    renders: usize,
    /// Where the side panel was drawn, once for each time.
    #[cfg(test)]
    pub(crate) placements: Vec<PanelPlacement>,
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
        let permission_prompts = cx.new(|_| PermissionPrompts::new(thread.clone()));
        let subagent_clocks = SubagentClocks::default();
        let timeline = cx.new(|cx| {
            Timeline::new(
                thread.clone(),
                layout.composer_height.clone(),
                pulses.clone(),
                permission_prompts.clone(),
                subagent_clocks.clone(),
                cx,
            )
        });
        let composer_area = cx.new(|cx| {
            ComposerArea::new(
                thread.clone(),
                branch,
                is_linked_worktree,
                usage,
                permission_prompts.clone(),
                subagent_clocks,
                layout.composer_max_height.clone(),
                layout.composer_width.clone(),
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &composer_area,
                window,
                |this, _, event, window, cx| match event {
                    ComposerEvent::Sent => {
                        this.timeline
                            .update(cx, |timeline, cx| timeline.close_subagent(cx));
                        this.jump_to_latest(cx)
                    }
                    ComposerEvent::ShowChanges(file) => {
                        this.show_panel(window, cx);
                        if let Some((file, inspector)) = file.as_ref().zip(this.inspector.as_ref())
                        {
                            inspector.update(cx, |inspector, cx| inspector.show_change(file, cx));
                        }
                    }
                    ComposerEvent::OpenFile(path) => {
                        this.show_panel(window, cx);
                        if let Some(inspector) = this.inspector.as_ref() {
                            let path = path.clone();
                            inspector.update(cx, move |inspector, cx| {
                                inspector.open_file(path, window, cx)
                            });
                        }
                    }
                    ComposerEvent::OpenInFlint(path) => {
                        open_in_editor::show_file_in_editor(path.clone(), window, cx);
                    }
                    ComposerEvent::ShowTool(id) => this.timeline.update(cx, |timeline, cx| {
                        timeline.close_subagent(cx);
                        timeline.scroll_to_tool(id, cx)
                    }),
                    ComposerEvent::ToggleSubagent(key) => {
                        this.timeline.update(cx, |timeline, cx| {
                            timeline.toggle_subagent(key.clone(), window, cx)
                        })
                    }
                    ComposerEvent::OpenTerminal => this.open_terminal(window, cx),
                },
            ),
            cx.subscribe_in(
                &timeline,
                window,
                |this, timeline, event, window, cx| match event {
                    TimelineEvent::OpenedSubagent(key) => {
                        this.composer_area.update(cx, |composer_area, cx| {
                            composer_area.set_opened_subagent(key.clone(), cx)
                        });
                        let view_had_focus = key.is_none()
                            && timeline
                                .read(cx)
                                .subagent_focus
                                .contains_focused(window, cx);
                        if view_had_focus {
                            window.focus(&this.composer.focus_handle(cx), cx);
                        }
                    }
                    TimelineEvent::TextsChanged => {}
                    TimelineEvent::OpenFile(path) => {
                        this.show_panel(window, cx);
                        if let Some(inspector) = this.inspector.as_ref() {
                            let path = path.clone();
                            inspector.update(cx, move |inspector, cx| {
                                inspector.open_file(path, window, cx)
                            });
                        }
                    }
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
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                if visibility.is_visible() {
                    cx.notify();
                } else {
                    this.pause_media(cx);
                }
            }),
        ];
        let directory = thread.read(cx).directory.clone();
        let fs = AppState::try_global(cx).map(|app_state| app_state.fs.clone());
        let read_folder = cx.spawn(async move |this, cx| {
            let Some(fs) = fs else {
                return;
            };
            // The panel reads the folder again, and says so if it cannot.
            if let Ok(folder) = Folder::read(fs.as_ref(), &directory).await {
                this.update(cx, |this, _| this.folder = Some(folder)).ok();
            }
        });
        Self {
            composer: composer_area.read(cx).composer().clone(),
            thread,
            is_linked_worktree,
            timeline,
            composer_area,
            permission_prompts,
            layout,
            pulses,
            inspector: None,
            folder: None,
            _read_folder: read_folder,
            _inspector_events: None,
            review_open: false,
            review_presence: SurfacePresence::new(),
            room: Rc::default(),
            conversation_covered: false,
            focus_handle: cx.focus_handle(),
            transcript_focus: cx.focus_handle(),
            find: None,
            find_return_focus: None,
            _find_subscription: None,
            #[cfg(test)]
            renders: 0,
            #[cfg(test)]
            placements: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn composer(&self) -> &Entity<Editor> {
        &self.composer
    }

    fn transcript_has_text_focus(&self, window: &Window, cx: &App) -> bool {
        if self.conversation_covered {
            return false;
        }
        if self.transcript_focus.is_focused(window)
            || self.timeline.read(cx).subagent_focus.is_focused(window)
        {
            return true;
        }
        let stack = window.context_stack();
        !stack.iter().any(|context| context.contains("Elicitation"))
            && stack
                .last()
                .is_some_and(|context| context.contains("Markdown"))
    }

    fn focus_composer_for_transcript(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    fn transcript_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.transcript_has_text_focus(window, cx) {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.function {
            return;
        }
        let Some(typed) = event.keystroke.key_char.as_deref() else {
            return;
        };
        if typed.is_empty() || typed.chars().any(char::is_control) {
            return;
        }
        self.focus_composer_for_transcript(window, cx);
        self.composer
            .update(cx, |editor, cx| editor.handle_input(typed, window, cx));
        cx.stop_propagation();
    }

    fn transcript_paste(
        &mut self,
        _: &editor::actions::Paste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.transcript_has_text_focus(window, cx) {
            cx.propagate();
            return;
        }
        self.focus_composer_for_transcript(window, cx);
        window.dispatch_action(Box::new(editor::actions::Paste), cx);
    }

    fn find_in_conversation(
        &mut self,
        _: &FindInConversation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.focus_and_select(window, cx));
            return;
        }
        let return_focus = window.focused(cx);
        let timeline = self.timeline.clone();
        let find = cx.new(|cx| FindBar::new(timeline, window, cx));
        let subscription =
            cx.subscribe_in(&find, window, |this, _, _: &DismissEvent, window, cx| {
                this.close_find(window, cx)
            });
        self.find = Some(find);
        self.find_return_focus = return_focus;
        self._find_subscription = Some(subscription);
        cx.notify();
    }

    fn find_next(&mut self, _: &FindNextMatch, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.next_match(cx));
        }
    }

    fn find_previous(&mut self, _: &FindPreviousMatch, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.previous_match(cx));
        }
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.take();
        self._find_subscription.take();
        let focus = self
            .find_return_focus
            .take()
            .unwrap_or_else(|| self.composer.focus_handle(cx));
        window.focus(&focus, cx);
        cx.notify();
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

    /// How often the transcript was drawn.
    #[cfg(test)]
    pub(crate) fn timeline_renders(&self, cx: &App) -> usize {
        self.timeline.read(cx).renders
    }

    pub fn toggle_review(&mut self, _: &ToggleReview, window: &mut Window, cx: &mut Context<Self>) {
        if self.review_open {
            self.review_open = false;
            self.pause_media(cx);
            let was_covered = std::mem::take(&mut self.conversation_covered);
            // The panel takes what it has focused with it.
            if was_covered
                || self.inspector.as_ref().is_some_and(|inspector| {
                    inspector.focus_handle(cx).contains_focused(window, cx)
                })
            {
                self.focus_uncovered_composer(window, cx);
            }
            cx.notify();
        } else {
            self.show_panel(window, cx);
        }
    }

    /// Stops what would go on being heard although the session or its panel is out of sight.
    pub(crate) fn pause_media(&mut self, cx: &mut Context<Self>) {
        if let Some(inspector) = &self.inspector {
            inspector.update(cx, |inspector, cx| inspector.pause_videos(cx));
        }
    }

    fn answer_permission(&mut self, kind: PermissionOptionKind, cx: &mut Context<Self>) {
        let answered = self
            .permission_prompts
            .update(cx, |prompts, cx| prompts.answer_first(kind, cx));
        if !answered {
            cx.propagate();
        }
    }

    /// Whether a digit belongs to a text: a message or an answer that was begun, or any other
    /// field.
    fn is_digit_typed(&self, window: &Window, cx: &App) -> bool {
        if !self.composer.read(cx).text(cx).trim().is_empty() {
            return true;
        }
        if self.composer.focus_handle(cx).is_focused(window) {
            return false;
        }
        match self.composer_area.read(cx).focused_answer(window, cx) {
            Some(answer) => !answer.trim().is_empty(),
            None => window
                .context_stack()
                .last()
                .is_some_and(|context| context.contains("Editor")),
        }
    }

    fn pick_option_number(
        &mut self,
        digit: usize,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if plain && self.is_digit_typed(window, cx) {
            cx.propagate();
            return;
        }
        let picked = self
            .composer_area
            .update(cx, |area, cx| area.pick_option_number(digit, window, cx));
        if !picked {
            cx.propagate();
        }
    }

    /// Listens to the keys that scroll the transcript.
    fn with_scroll_actions(&self, element: Div) -> Div {
        fn scrolls<A: gpui::Action>(
            element: Div,
            timeline: &Entity<Timeline>,
            scroll: fn(&mut Timeline, &Window, &mut Context<Timeline>),
        ) -> Div {
            let timeline = timeline.clone();
            element.on_action(move |_: &A, window, cx| {
                timeline.update(cx, |timeline, cx| scroll(timeline, window, cx))
            })
        }
        let timeline = &self.timeline;
        let element = scrolls::<ScrollPageUp>(element, timeline, |timeline, _, cx| {
            timeline.scroll_pages(-1., cx)
        });
        let element = scrolls::<ScrollPageDown>(element, timeline, |timeline, _, cx| {
            timeline.scroll_pages(1., cx)
        });
        let element = scrolls::<ScrollLineUp>(element, timeline, |timeline, window, cx| {
            timeline.scroll_lines(-SCROLLED_LINES, window, cx)
        });
        let element = scrolls::<ScrollLineDown>(element, timeline, |timeline, window, cx| {
            timeline.scroll_lines(SCROLLED_LINES, window, cx)
        });
        let element = scrolls::<ScrollToTop>(element, timeline, |timeline, _, cx| {
            timeline.scroll_to_row(0, cx)
        });
        let element =
            scrolls::<ScrollToBottom>(element, timeline, |timeline, _, cx| timeline.follow_end(cx));
        let element = scrolls::<ScrollToPreviousPrompt>(element, timeline, |timeline, _, cx| {
            timeline.scroll_to_previous_prompt(cx)
        });
        scrolls::<ScrollToNextPrompt>(element, timeline, |timeline, _, cx| {
            timeline.scroll_to_next_prompt(cx)
        })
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
        self._inspector_events = Some(cx.subscribe_in(
            &inspector,
            window,
            |this, _, event: &InspectorEvent, window, cx| match event {
                InspectorEvent::OpenInFlint(path) => {
                    open_in_editor::show_file_in_editor(path.clone(), window, cx);
                }
                InspectorEvent::Close => this.toggle_review(&ToggleReview, window, cx),
            },
        ));
        if let Some(folder) = self.folder.take() {
            inspector.update(cx, |inspector, _| inspector.show_folder(folder));
        }
        self.inspector = Some(inspector.clone());
        Some(inspector)
    }

    /// Shows the side panel with the changes.
    pub fn show_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.update(cx, |inspector, cx| inspector.show_changes(cx));
        }
        self.open_review(window, cx);
    }

    fn open_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.review_open, true) {
            self.read_review_again(window, cx);
        }
        cx.notify();
    }

    /// Files may have changed while the side panel was out of sight.
    pub(crate) fn read_review_again(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.review_panel() {
            inspector.update(cx, |inspector, cx| inspector.read_disk_again(window, cx));
        }
    }

    /// Shows the side panel with the folder's files beside what it shows, or hides the files
    /// again.
    pub fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            let hide = self.review_open && inspector.read(cx).shows_tree(window);
            inspector.update(cx, |inspector, cx| {
                inspector.request_tree(!hide, window, cx)
            });
            self.open_review(window, cx);
        }
    }

    pub(crate) fn review_panel(&self) -> Option<&Entity<Inspector>> {
        self.inspector.as_ref().filter(|_| self.review_open)
    }

    fn cover_conversation(&mut self, covered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was_covered = std::mem::replace(&mut self.conversation_covered, covered);
        if !covered {
            if was_covered {
                self.focus_uncovered_composer(window, cx);
            }
            return;
        }
        if let Some(inspector) = &self.inspector
            && (!was_covered || self.composer.focus_handle(cx).is_focused(window))
        {
            window.focus(&inspector.focus_handle(cx), cx);
        }
    }

    fn focus_uncovered_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.composer.focus_handle(cx), cx);
        window.defer(cx, |window, _| window.refresh());
    }

    /// Tells the view how wide it is about to be drawn. Measured, it is only known afterwards, and
    /// the panel would have the width of the last frame.
    pub(crate) fn set_room(&self, room: Pixels) {
        self.room.set(room);
    }

    fn measure_room(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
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

    pub fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(inspector) = self.inspector(window, cx) {
            inspector.read(cx).open_terminal(cx);
        }
    }
}

impl Focusable for ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.inspector {
            Some(inspector) if self.conversation_covered => inspector.focus_handle(cx),
            Some(_) | None => self.composer.focus_handle(cx),
        }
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
            permission_prompts: self.permission_prompts.clone(),
            layout: self.layout.clone(),
            pulses: self.pulses.clone(),
            find: self.find.clone(),
        };
        let column_gap = IslandMetrics::current(cx).column_gap;
        let room = self.room.get();
        let placement = panel_placement(
            room,
            inspector::panel_width(window.viewport_size().width),
            column_gap,
        );
        #[cfg(test)]
        if self.review_open {
            self.placements.push(placement);
        }
        let covers = placement == PanelPlacement::OverConversation;
        let thread = self.thread.read(cx);
        let awaits_answer = !thread.permissions.is_empty() || !thread.elicitations.is_empty();
        let review_open = self.review_panel().is_some() && !(covers && awaits_answer);
        let covered = review_open && covers;
        self.cover_conversation(covered, window, cx);
        let panel_width = match placement {
            PanelPlacement::Beside(width) => width,
            PanelPlacement::OverConversation => room,
        };
        if let Some(inspector) = self.review_panel().filter(|_| review_open).cloned() {
            inspector.update(cx, |inspector, cx| {
                inspector.place(panel_width, covered, cx)
            });
        }
        self.review_presence
            .sync(review_open, SurfaceMotion::side_panel(PanelEdge::Right), cx);
        let review = self
            .inspector
            .as_ref()
            .filter(|_| self.review_presence.is_mounted())
            .map(|inspector| {
                div()
                    .h_full()
                    .map(|slot| {
                        if review_open {
                            slot.flex_none()
                                .w(panel_width)
                                .debug_selector(|| "review-slot".into())
                        } else {
                            slot.absolute().top_0().right_0()
                        }
                    })
                    .child(present_island(
                        &self.review_presence,
                        "review-panel",
                        PanelEdge::Right,
                        inspector
                            .clone()
                            .cached(StyleRefinement::default().size_full()),
                        cx,
                    ))
            });
        h_flex()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::toggle_review))
            .on_action(cx.listener(|this, _: &AllowOnce, _, cx| {
                this.answer_permission(PermissionOptionKind::AllowOnce, cx)
            }))
            .on_action(cx.listener(|this, _: &AllowAlways, _, cx| {
                this.answer_permission(PermissionOptionKind::AllowAlways, cx)
            }))
            .on_action(cx.listener(|this, _: &RejectOnce, _, cx| {
                this.answer_permission(PermissionOptionKind::RejectOnce, cx)
            }))
            .on_action(cx.listener(|this, _: &DismissElicitation, window, cx| {
                window.focus(&this.composer.focus_handle(cx), cx);
            }))
            .on_action(cx.listener(|this, _: &PickOption1, window, cx| {
                this.pick_option_number(1, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption2, window, cx| {
                this.pick_option_number(2, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption3, window, cx| {
                this.pick_option_number(3, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption4, window, cx| {
                this.pick_option_number(4, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption5, window, cx| {
                this.pick_option_number(5, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption6, window, cx| {
                this.pick_option_number(6, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption7, window, cx| {
                this.pick_option_number(7, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption8, window, cx| {
                this.pick_option_number(8, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PickOption9, window, cx| {
                this.pick_option_number(9, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption1, window, cx| {
                this.pick_option_number(1, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption2, window, cx| {
                this.pick_option_number(2, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption3, window, cx| {
                this.pick_option_number(3, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption4, window, cx| {
                this.pick_option_number(4, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption5, window, cx| {
                this.pick_option_number(5, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption6, window, cx| {
                this.pick_option_number(6, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption7, window, cx| {
                this.pick_option_number(7, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption8, window, cx| {
                this.pick_option_number(8, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AltPickOption9, window, cx| {
                this.pick_option_number(9, false, window, cx)
            }))
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .overflow_hidden()
            .gap(column_gap)
            .child(self.measure_room(cx))
            .when(!covered, |this| {
                this.child(
                    self.with_scroll_actions(div())
                        .on_action(|_: &menu::SelectNext, window, cx| window.focus_next(cx))
                        .on_action(|_: &menu::SelectPrevious, window, cx| window.focus_prev(cx))
                        .key_context("AgentThread")
                        .track_focus(&self.transcript_focus)
                        .on_key_down(cx.listener(Self::transcript_key_down))
                        .on_action(cx.listener(Self::transcript_paste))
                        .on_action(cx.listener(Self::find_in_conversation))
                        .on_action(cx.listener(Self::find_next))
                        .on_action(cx.listener(Self::find_previous))
                        .debug_selector(|| "thread-island".into())
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .child(ui::island(conversation, cx)),
                )
            })
            .children(review)
    }
}

/// How the parts of the conversation were placed last.
#[derive(Default)]
struct ConversationLayout {
    /// How high the composer and its cards may get; the composer's view reads it.
    composer_max_height: Rc<Cell<Pixels>>,
    composer_width: Rc<Cell<Pixels>>,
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
    permission_prompts: Entity<PermissionPrompts>,
    layout: Rc<ConversationLayout>,
    pulses: Pulses,
    find: Option<Entity<FindBar>>,
}

struct PlacedConversation {
    timeline: AnyElement,
    composer_area: AnyElement,
    jump_to_latest: Option<AnyElement>,
    find: Option<AnyElement>,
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
        // A window that draws everything again shows changes that the composer has not told of yet.
        if layout.measured_for.get() == Some(measured_for) && !window.is_refreshing() {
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
        layout.composer_width.set(available.width);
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
        floating_card(cx)
            .debug_selector(|| "thread-jump-to-latest".into())
            .w_auto()
            .rounded(px(JUMP_TO_LATEST_HEIGHT / 2.))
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
        let available = bounds.size;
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
        timeline.prepaint_at(bounds.origin, window, cx);

        PermissionPrompts::transcript_was_placed(
            &self.permission_prompts,
            bounds.top()..composer_top,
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
        let find = self.find.as_ref().map(|find| {
            let mut find = find.clone().into_any_element();
            let size = find.layout_as_root(
                size(
                    AvailableSpace::Definite(px(380.)),
                    AvailableSpace::MinContent,
                ),
                window,
                cx,
            );
            find.prepaint_at(
                point(bounds.right() - size.width - px(8.), bounds.top() + px(8.)),
                window,
                cx,
            );
            find
        });
        PlacedConversation {
            timeline,
            composer_area,
            jump_to_latest,
            find,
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
        let composer_pulses = self.composer_area.read(cx).pulses.clone();
        composer_pulses.paint(self.view.entity_id(), window, cx);
        if let Some(jump_to_latest) = &mut placed.jump_to_latest {
            jump_to_latest.paint(window, cx);
        }
        if let Some(find) = &mut placed.find {
            find.paint(window, cx);
        }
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

#[cfg(test)]
pub(crate) mod composer_tests;
