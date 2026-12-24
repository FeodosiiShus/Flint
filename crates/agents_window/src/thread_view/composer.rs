//! What floats over the end of the transcript: the box to answer the agent in, what the agent
//! waits on above it, and the session's numbers below it. It is a view of its own, so typing
//! draws nothing of the transcript, and the transcript growing nothing of it.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use chrono::Utc;
use editor::{Editor, EditorEvent, HighlightKey, MultiBufferOffset};
use gpui::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable,
    HighlightStyle, Pixels, Point, Rems, ScrollHandle, SharedString, Subscription, Task,
    UniformListScrollHandle, WeakEntity, Window, deferred, px, rems,
};
use picker::Picker;
use theme::ActiveTheme as _;
use ui::{
    CircularProgress, ContextMenu, GatedSurface as _, LoadingGate, PopoverMenu, PopoverMenuHandle,
    ReadyGate, SurfaceMotion, SurfacePresence, Tooltip, prelude::*,
};
use zed_actions::editor::{MoveDown, MoveUp};

use super::{
    TIMELINE_WIDTH,
    activity_bar::ActivitySection,
    elicitation_card::ElicitationCard,
    format::{
        format_cost, format_credits, format_duration, format_rate, format_tokens, live_rate_label,
    },
    image_paste::PastedImage,
    model_picker::{ModelPickerDelegate, model_button_label},
    named,
    omp_panel::OmpTab,
    permission_prompts::{PermissionPrompts, is_in_transcript},
    session_controls::SessionPickerDelegate,
    suggestions::{SuggestionKind, Suggestions},
    tool_body::{ToolCache, ToolLook, render_sections},
};
use crate::{
    COMPOSER_CONTROL_RADIUS, SendMessage, StopTurn, composer_card,
    harness::Harness,
    text_style::{AgentText, text_field},
    thread::{
        AgentThread, OptionCategory, PendingPermission, ThreadEvent, ThreadOption, ThreadStatus,
        TurnStats, keywords,
        kiro::{self, KiroTab},
        mentions::FileIndex,
    },
    usage::{self, UsageMonitor, UsageReport, UsageState},
};

/// How high the details of a permission get above the composer before they scroll, so that its
/// answers stay in sight.
const MAX_PERMISSION_DETAILS_HEIGHT: Rems = rems(18.);

const TRANSCRIPT_FADE_HEIGHT: Pixels = px(24.);
const TRANSCRIPT_FADE_STEPS: usize = 12;

const CONTEXT_RING_SIZE: Pixels = px(16.);
/// From here on the agent soon has to forget something.
const NEARLY_FULL_CONTEXT_PERCENT: f32 = 85.;

/// While text only streams into the transcript, the numbers under the composer are drawn again this often.
const STREAMING_REFRESH: Duration = Duration::from_millis(250);

pub(crate) enum ComposerEvent {
    /// Something was sent, so the end of the transcript is what to look at.
    Sent,
    /// The changes are to be reviewed, starting with the given file.
    ShowChanges(Option<PathBuf>),
    /// The tool call with this id is to be scrolled to.
    ShowTool(SharedString),
    OpenTerminal,
}

/// What the user wrote in the composer and has not sent.
pub(crate) struct ComposerDraft {
    pub(crate) text: String,
    images: Vec<PastedImage>,
}

/// The panel of a harness that is open above the composer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HarnessPanel {
    Kiro(KiroTab),
    Omp(OmpTab),
}

/// What tells the cards above the composer apart, so that each comes in once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ComposerCard {
    SignIn,
    Permissions,
    Elicitation(EntityId),
    Activity,
    KiroStatus,
    OmpStatus,
}

pub(crate) struct ComposerArea {
    pub(super) thread: Entity<AgentThread>,
    pub(super) composer: Entity<Editor>,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    /// Subscription numbers of harnesses that report them outside the
    /// session; omp's come from the session itself.
    usage: Entity<UsageMonitor>,
    /// How much of the conversation's height the composer and the cards above it may take.
    max_height: Rc<Cell<Pixels>>,
    pub(super) cards_scroll: ScrollHandle,
    pub(super) history_menu: PopoverMenuHandle<Picker<SessionPickerDelegate>>,
    pub(super) pasted_images: Vec<PastedImage>,
    /// The tab of Kiro's panel that is open, if any.
    pub(super) kiro_tab: Option<KiroTab>,
    pub(super) omp_tab: Option<OmpTab>,
    /// The harness panel drawn last, which is still drawn while it fades out.
    harness_panel: Option<HarnessPanel>,
    harness_panel_presence: SurfacePresence,
    pub(super) harness_panel_gate: Option<ReadyGate>,
    pub(super) harness_panel_scroll: ScrollHandle,
    pub(super) harness_panel_loading: LoadingGate,
    pub(super) suggestions_loading: LoadingGate,
    /// The cards above the composer now; `None` until it is drawn for the first time.
    cards: Option<HashMap<ComposerCard, SurfacePresence>>,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    /// The parts of the activity bar shown the other way than at first.
    pub(super) toggled_sections: HashSet<ActivitySection>,
    /// The box a waiting message is changed in.
    pub(super) queued_edit: Option<(Entity<Editor>, Subscription)>,
    pub(crate) suggestions: Option<Suggestions>,
    pub(super) suggestion_scroll: UniformListScrollHandle,
    /// The session folder's files for `@`, built when first needed.
    pub(crate) mention_index: Option<Arc<FileIndex>>,
    pub(super) mention_index_built: Option<Instant>,
    pub(super) mention_index_building: bool,
    pub(super) mention_cancel: Arc<AtomicBool>,
    /// The keyword colours painted in the composer now.
    pub(super) highlighted_stops: Vec<usize>,
    pub(super) _mention_index_task: Task<()>,
    pub(super) _mention_search: Task<()>,
    pub(super) elicitation_cards: Vec<Entity<ElicitationCard>>,
    elicitation_subscriptions: Vec<Subscription>,
    /// The tools permission is asked for, with their diffs ready to draw.
    permission_tools: ToolCache,
    streaming_refresh: Option<Task<()>>,
    #[cfg(test)]
    pub(crate) renders: usize,
    #[cfg(test)]
    pub(super) menus_built: Rc<Cell<usize>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ComposerEvent> for ComposerArea {}

impl ComposerArea {
    pub(super) fn new(
        thread: Entity<AgentThread>,
        branch: Option<SharedString>,
        is_linked_worktree: bool,
        usage: Entity<UsageMonitor>,
        permission_prompts: Entity<PermissionPrompts>,
        max_height: Rc<Cell<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match thread.read(cx).harness {
            Harness::Omp => "Send follow-up…  / for commands, @ for files, ^ for models",
            Harness::Codex => "Send follow-up…  / for commands, $ for skills, @ for files",
            Harness::ClaudeCode | Harness::KiroCli => {
                "Send follow-up…  / for commands, @ for files"
            }
        };
        let composer = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 10, window, cx);
            editor.set_placeholder_text(placeholder, window, cx);
            editor
        });
        let subscriptions = vec![
            cx.observe_in(&thread, window, |this, thread, window, cx| {
                this.take_requested_kiro_tab(cx);
                this.take_omp_extension_output(&thread, window, cx);
                this.sync_elicitation_cards(window, cx);
                // New commands from the agent show in an open list right away.
                if this
                    .suggestions
                    .as_ref()
                    .is_some_and(|suggestions| suggestions.kind == SuggestionKind::Commands)
                {
                    this.update_suggestions(cx);
                }
                this.streaming_refresh = None;
                cx.notify();
            }),
            cx.subscribe(&thread, |this, _, event, cx| this.follow_thread(event, cx)),
            cx.subscribe(&composer, |this, _, event: &EditorEvent, cx| match event {
                EditorEvent::BufferEdited => {
                    this.paint_keywords(cx);
                    this.update_suggestions(cx);
                }
                EditorEvent::SelectionsChanged { .. } => this.update_suggestions(cx),
                _ => {}
            }),
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe(&permission_prompts, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            thread,
            composer,
            branch,
            is_linked_worktree,
            usage,
            max_height,
            cards_scroll: ScrollHandle::new(),
            history_menu: PopoverMenuHandle::default(),
            pasted_images: Vec::new(),
            kiro_tab: None,
            omp_tab: None,
            harness_panel: None,
            harness_panel_presence: SurfacePresence::new(),
            harness_panel_gate: None,
            harness_panel_scroll: ScrollHandle::new(),
            harness_panel_loading: LoadingGate::new(),
            suggestions_loading: LoadingGate::new(),
            cards: None,
            permission_prompts,
            toggled_sections: HashSet::default(),
            queued_edit: None,
            suggestions: None,
            suggestion_scroll: UniformListScrollHandle::new(),
            mention_index: None,
            mention_index_built: None,
            mention_index_building: false,
            mention_cancel: Arc::new(AtomicBool::new(false)),
            highlighted_stops: Vec::new(),
            _mention_index_task: Task::ready(()),
            _mention_search: Task::ready(()),
            elicitation_cards: Vec::new(),
            elicitation_subscriptions: Vec::new(),
            permission_tools: ToolCache::default(),
            streaming_refresh: None,
            #[cfg(test)]
            renders: 0,
            #[cfg(test)]
            menus_built: Rc::default(),
            _subscriptions: subscriptions,
        };
        this.sync_elicitation_cards(window, cx);
        this
    }

    pub(crate) fn composer(&self) -> &Entity<Editor> {
        &self.composer
    }

    /// Whether something the user wrote here would be lost with the composer.
    pub(crate) fn has_unsent_messages(&self, cx: &App) -> bool {
        !self.composer.read(cx).text(cx).trim().is_empty()
            || !self.thread.read(cx).queue().is_empty()
    }

    pub(crate) fn draft(&self, cx: &App) -> ComposerDraft {
        ComposerDraft {
            text: self.composer.read(cx).text(cx),
            images: self.pasted_images.clone(),
        }
    }

    pub(crate) fn restore_draft(
        &mut self,
        draft: ComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pasted_images = draft.images;
        self.composer.update(cx, |editor, cx| {
            editor.set_text(draft.text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
    }

    /// Draws the composer again for what the thread only tells with an event: at once for what it
    /// shows, and a few times a second for the numbers that follow the transcript.
    fn follow_thread(&mut self, event: &ThreadEvent, cx: &mut Context<Self>) {
        match event {
            ThreadEvent::NewEntry
            | ThreadEvent::EntryUpdated(_)
            | ThreadEvent::EntriesRemoved(_)
            | ThreadEvent::EntriesReset => {
                if self.shows_entries(cx) {
                    cx.notify();
                } else if self.streaming_refresh.is_none() {
                    self.streaming_refresh = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(STREAMING_REFRESH).await;
                        this.update(cx, |this, cx| {
                            this.streaming_refresh = None;
                            cx.notify();
                        })
                        .ok();
                    }));
                }
            }
            ThreadEvent::QueueChanged | ThreadEvent::OptionsChanged => cx.notify(),
            // A notification comes with these.
            ThreadEvent::MessageSent
            | ThreadEvent::SessionChanged { .. }
            | ThreadEvent::StatusChanged
            | ThreadEvent::TitleChanged
            | ThreadEvent::TurnFinished
            | ThreadEvent::SpawnSession { .. } => {}
        }
    }

    /// Whether something above the composer is made of the transcript's entries.
    fn shows_entries(&self, cx: &App) -> bool {
        !self.thread.read(cx).permissions.is_empty() || self.kiro_tab == Some(KiroTab::Rewind)
    }

    /// Draws the clock of a running turn again.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        if matches!(self.thread.read(cx).status, ThreadStatus::Working { .. }) {
            cx.notify();
        }
    }

    pub(super) fn send_message(
        &mut self,
        _: &SendMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_or_accept_suggestion(window, cx);
    }

    pub(crate) fn send_or_accept_suggestion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_open_suggestions(cx) && !self.is_selected_suggestion_typed(cx) {
            self.accept_selected_suggestion(window, cx);
            return;
        }
        self.send_composer_text(window, cx);
    }

    fn send_composer_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        self.suggestions = None;
        let text = self.composer.read(cx).text(cx);
        if text.trim().is_empty() {
            return;
        }
        let consumed = self.run_kiro_view_command(&text, window, cx)
            || self.run_flint_command(&text, window, cx);
        if consumed {
            self.pasted_images.clear();
        } else {
            let images = self.take_pasted_images(&text);
            self.thread.update(cx, |thread, cx| {
                thread.attach_images(images);
                thread.send(text, cx)
            });
        }
        self.composer
            .update(cx, |editor, cx| editor.set_text("", window, cx));
        cx.emit(ComposerEvent::Sent);
        cx.notify();
    }

    pub(crate) fn can_send(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        !thread.omp.in_terminal
            && !matches!(
                thread.status,
                ThreadStatus::Failed(_) | ThreadStatus::Closed(_)
            )
    }

    /// Closes the open list of suggestions, or else stops the turn; false when there was neither.
    pub(super) fn stop(&mut self, cx: &mut Context<Self>) -> bool {
        if self.suggestions.take().is_some() {
            cx.notify();
            return true;
        }
        if !self.thread.read(cx).status.is_running() {
            return false;
        }
        self.cancel_turn(cx);
        true
    }

    pub(super) fn cancel_turn(&mut self, cx: &mut Context<Self>) {
        if !self.thread.read(cx).status.is_running() {
            return;
        }
        self.suggestions = None;
        self.thread.update(cx, |thread, cx| thread.cancel(cx));
        cx.notify();
    }

    /// Paints the words the harness acts on, the way its terminal does.
    fn paint_keywords(&mut self, cx: &mut Context<Self>) {
        let harness = self.thread.read(cx).harness;
        if !keywords::has_keywords(harness) {
            return;
        }
        let previous_stops = std::mem::take(&mut self.highlighted_stops);
        self.highlighted_stops = paint_keywords(&self.composer, harness, previous_stops, cx);
    }

    /// The permissions the transcript does not show at the moment, or never does.
    fn render_permissions(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let prompts = self.permission_prompts.read(cx);
        let cards = thread
            .permissions
            .iter()
            .enumerate()
            .filter(|(_, permission)| prompts.floats(permission, cx))
            .map(|(index, permission)| {
                let tool_id =
                    is_in_transcript(thread, permission).then(|| permission.tool_call_id.clone());
                composer_card(cx)
                    .debug_selector(move || format!("permission-card-{index}"))
                    .overflow_hidden()
                    .border_1()
                    .border_color(cx.theme().status().warning_border)
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .px_2()
                            .py_1p5()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::Small)
                                    .color(Color::Warning),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(permission.title.clone())),
                            )
                            .children(tool_id.map(|tool_id| {
                                named(
                                    format!("show-permission-{index}"),
                                    Button::new(("show-permission", index), "Show")
                                        .size(ButtonSize::Compact)
                                        .label_size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .tooltip(Tooltip::text("Scroll to the Tool Call"))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(ComposerEvent::ShowTool(tool_id.clone()))
                                        })),
                                )
                            })),
                    )
                    .children(self.render_permission_details(index, permission, window, cx))
                    .child(PermissionPrompts::render_answers(
                        &self.permission_prompts,
                        index,
                        permission,
                        cx,
                    ))
            })
            .collect::<Vec<_>>();
        (!cards.is_empty()).then(|| v_flex().gap_2().children(cards).into_any_element())
    }

    /// What a permission is asked for, as the terminal's prompt shows it: the
    /// plan Claude Code's ExitPlanMode wants approved, the edit or the
    /// command; and the subagent that asks.
    fn render_permission_details(
        &self,
        index: usize,
        permission: &PendingPermission,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let asker = permission
            .child_session
            .as_ref()
            .and_then(|child| thread.children.get(child))
            .map(|child| {
                Label::new(format!("Asked by the {} subagent", child.label()))
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            });
        let details = thread
            .permission_tool(permission)
            .and_then(|tool| {
                self.permission_tools
                    .prepare(
                        permission.child_session.as_ref(),
                        ToolLook::Plain,
                        tool,
                        true,
                    )
                    .sections
            })
            .filter(|sections| !sections.is_empty());
        if asker.is_none() && details.is_none() {
            return None;
        }
        Some(
            v_flex()
                .id(("permission-details", index))
                .debug_selector(move || format!("permission-details-{index}"))
                .w_full()
                .min_w_0()
                .max_h(MAX_PERMISSION_DETAILS_HEIGHT)
                .overflow_y_scroll()
                .px_2()
                .pb_2()
                .gap_2()
                .children(asker)
                .when_some(details, |this, sections| {
                    this.children(
                        render_sections(
                            &format!("permission-{}", permission.request_id),
                            &sections,
                            &thread.directory,
                            window,
                            cx,
                        )
                        .into_iter()
                        .map(|section| div().flex_none().w_full().min_w_0().child(section)),
                    )
                })
                .into_any_element(),
        )
    }

    /// Keeps one card per form the agent waits on, so what the user has
    /// typed into one survives the others coming and going.
    fn sync_elicitation_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let elicitations = &self.thread.read(cx).elicitations;
        let unchanged = elicitations.len() == self.elicitation_cards.len()
            && elicitations
                .iter()
                .zip(&self.elicitation_cards)
                .all(|(elicitation, card)| &elicitation.request_id == card.read(cx).request_id());
        if unchanged {
            return;
        }
        let elicitations = elicitations.clone();
        let mut previous = std::mem::take(&mut self.elicitation_cards);
        for elicitation in elicitations {
            let position = previous
                .iter()
                .position(|card| card.read(cx).request_id() == &elicitation.request_id);
            let card = match position {
                Some(position) => previous.remove(position),
                None => {
                    let thread = self.thread.downgrade();
                    cx.new(|cx| ElicitationCard::new(thread, elicitation, window, cx))
                }
            };
            self.elicitation_cards.push(card);
        }
        self.elicitation_subscriptions = self
            .elicitation_cards
            .iter()
            .map(|card| cx.observe(card, |_, _, cx| cx.notify()))
            .collect();
        // The answered card takes its focused field with it.
        if previous
            .iter()
            .any(|card| card.focus_handle(cx).contains_focused(window, cx))
        {
            window.focus(&self.composer.focus_handle(cx), cx);
        }
    }

    fn render_options(&self, cx: &App) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let is_kiro = thread.harness == Harness::KiroCli;
        let mut options = thread
            .options
            .iter()
            .filter(|option| option.choices.len() > 1)
            .filter(|option| !is_kiro || !kiro::is_session_setting(&option.id))
            .collect::<Vec<_>>();
        options.sort_by_key(|option| match option.category {
            OptionCategory::Model => 0,
            OptionCategory::Mode => 1,
            OptionCategory::Thinking => 2,
            OptionCategory::Other => 3,
        });
        options
            .into_iter()
            .map(|option| match option.category {
                OptionCategory::Model => self.render_model_picker(option),
                OptionCategory::Mode | OptionCategory::Thinking | OptionCategory::Other => {
                    self.render_option_menu(option)
                }
            })
            .collect()
    }

    /// An option's menu is built when it is opened, from what the option offers then.
    fn render_option_menu(&self, option: &ThreadOption) -> AnyElement {
        let id = SharedString::from(format!("thread-option-{}", option.id));
        let selector = id.clone();
        let thread = self.thread.downgrade();
        let option_id = option.id.clone();
        #[cfg(test)]
        let menus_built = self.menus_built.clone();
        div()
            .debug_selector(move || selector.to_string())
            .child(
                PopoverMenu::new(id)
                    .menu(move |window, cx| {
                        #[cfg(test)]
                        menus_built.set(menus_built.get() + 1);
                        option_menu(&thread, &option_id, window, cx)
                    })
                    .trigger_with_tooltip(
                        option_trigger("option-menu-trigger", option.current_name()),
                        Tooltip::text(option.name.clone()),
                    )
                    .anchor(gpui::Anchor::BottomLeft),
            )
            .into_any_element()
    }

    /// Models go in a searchable list grouped by provider: omp offers
    /// hundreds.
    fn render_model_picker(&self, option: &ThreadOption) -> AnyElement {
        let thread = self.thread.downgrade();
        let option_id = option.id.clone();
        let tooltip: SharedString = match option
            .choices
            .iter()
            .find(|choice| choice.value == option.current)
            .and_then(|choice| choice.group.clone())
        {
            Some(provider) => format!("{} · {provider}", option.name).into(),
            None => option.name.clone(),
        };
        div()
            .min_w_0()
            .debug_selector(|| "thread-model-picker".into())
            .child(
                PopoverMenu::new(SharedString::from(format!("thread-option-{}", option.id)))
                    .menu(move |window, cx| {
                        let delegate = thread
                            .read_with(cx, |current, _| {
                                let option = find_option(current, &option_id)?;
                                Some(ModelPickerDelegate::new(thread.clone(), option))
                            })
                            .ok()
                            .flatten()?;
                        Some(cx.new(|cx| {
                            Picker::list(delegate, window, cx)
                                .popover()
                                .initial_width(rems(26.))
                                .max_height(rems(28.))
                        }))
                    })
                    .trigger_with_tooltip(
                        option_trigger(
                            "model-picker-trigger",
                            model_button_label(&option.choices, &option.current).text(),
                        ),
                        Tooltip::text(tooltip),
                    )
                    .anchor(gpui::Anchor::BottomLeft),
            )
            .into_any_element()
    }

    /// Whether what is sent now waits for the turn to end instead of joining it.
    fn sending_queues(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        thread.status.is_running() && !thread.supports_steering && thread.kiro().is_none()
    }

    /// Stopping is always possible while a turn runs, and so is sending what is typed: the agent
    /// takes it into the turn or right after it.
    fn render_actions(&self, cx: &Context<Self>) -> AnyElement {
        let running = self.thread.read(cx).status.is_running();
        let has_text = !self.composer.read(cx).text(cx).trim().is_empty();
        let (icon, title) = if self.sending_queues(cx) {
            (IconName::QueueMessage, "Queue for After This Turn")
        } else {
            (IconName::ArrowUp, "Send")
        };
        h_flex()
            .flex_none()
            .gap_1()
            .when(!running || has_text, |this| {
                this.child(
                    IconButton::new("send-message", icon)
                        .style(ButtonStyle::Filled)
                        .corner_radius(COMPOSER_CONTROL_RADIUS)
                        .disabled(!self.can_send(cx))
                        .aria_label(title)
                        .tooltip(Tooltip::for_action_title(title, &SendMessage))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.send_or_accept_suggestion(window, cx)
                        })),
                )
            })
            .when(running, |this| {
                this.child(
                    IconButton::new("stop-turn", IconName::Stop)
                        .style(ButtonStyle::Filled)
                        .corner_radius(COMPOSER_CONTROL_RADIUS)
                        .icon_color(Color::Error)
                        .aria_label("Stop")
                        .tooltip(Tooltip::for_action_title("Stop", &StopTurn))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_turn(cx))),
                )
            })
            .into_any_element()
    }

    /// How full the agent's context window is in percent, and in words.
    pub(super) fn context_usage(&self, cx: &App) -> Option<(f32, String)> {
        let thread = self.thread.read(cx);
        Some(if let Some(context) = &thread.context {
            let percent = context.percent();
            (
                percent as f32,
                format!(
                    "Context: {} of {} tokens ({percent}%)",
                    format_tokens(context.used),
                    format_tokens(context.size),
                ),
            )
        } else {
            let percent = thread.context_percent?;
            (percent as f32, format!("Context: {percent:.1}% used"))
        })
    }

    /// The use of the context window as a ring; the numbers are in its tooltip.
    fn render_context_usage(&self, cx: &App) -> Option<AnyElement> {
        let (percent, tooltip) = self.context_usage(cx)?;
        let is_nearly_full = percent >= NEARLY_FULL_CONTEXT_PERCENT;
        Some(
            div()
                .id("context-usage")
                .debug_selector(|| "context-usage".into())
                .flex_none()
                .px_1()
                .child(
                    CircularProgress::new(percent.min(100.), 100., CONTEXT_RING_SIZE, cx)
                        .stroke_width(px(2.))
                        .progress_color(if is_nearly_full {
                            cx.theme().status().warning
                        } else {
                            cx.theme().colors().icon_muted
                        }),
                )
                .tooltip(Tooltip::text(tooltip))
                .into_any_element(),
        )
    }

    fn render_composer(&self, cx: &mut Context<Self>) -> AnyElement {
        let options = self.render_options(cx);
        let kiro_button = self.render_kiro_button(cx);
        let omp_button = self.render_omp_button(cx);
        let actions = self.render_actions(cx);
        composer_card(cx)
            .debug_selector(|| "thread-composer".into())
            .key_context("AgentComposer")
            .on_action(cx.listener(Self::send_message))
            .on_action(cx.listener(Self::cycle_mode))
            // Before the editor moves its cursor: the keys walk an open list.
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.move_suggestion(-1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.move_suggestion(1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                if this.paste_images(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Tab, window, cx| {
                if this.has_open_suggestions(cx) {
                    this.accept_selected_suggestion(window, cx);
                    cx.stop_propagation();
                }
            }))
            .gap_1()
            .p_2()
            .child(
                div()
                    .px_1()
                    .child(text_field(&self.composer, AgentText::Body, cx)),
            )
            .child(
                h_flex()
                    .gap_1()
                    .min_w_0()
                    .items_center()
                    .children(self.render_history_button(cx))
                    .children(kiro_button)
                    .children(omp_button)
                    .children(self.render_attach_button(cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .items_center()
                            .gap_0p5()
                            .children(options),
                    )
                    .children(self.render_context_usage(cx))
                    .child(actions),
            )
            .into_any_element()
    }

    /// The subscription numbers for the model the session runs: omp's own
    /// report for the model's provider, or the harness's sign-in otherwise.
    fn quota(&self, cx: &App) -> Option<UsageReport> {
        let thread = self.thread.read(cx);
        if thread.harness == Harness::Omp {
            let (provider, model_id) = thread.model_route()?;
            return usage::omp_quota(
                thread.quota_reports.as_ref()?,
                provider,
                model_id,
                Utc::now(),
            );
        }
        match self.usage.read(cx).state(thread.harness) {
            UsageState::Ready(report) | UsageState::Stale { report, .. } => Some(report.clone()),
            _ => None,
        }
    }

    /// Reads like omp's status line: what runs and what is left of the
    /// subscription on the left, what the session holds and spent on the right.
    fn render_footer(&self, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let status: SharedString = match &thread.status {
            ThreadStatus::Starting => format!("Starting {}…", thread.harness.name()).into(),
            ThreadStatus::Idle if thread.last_turn_failed() => "Last turn failed".into(),
            ThreadStatus::Idle => "Ready".into(),
            ThreadStatus::Working { since } => {
                format!("Working {}", format_duration(since.elapsed())).into()
            }
            ThreadStatus::NeedsApproval => "Waiting for approval".into(),
            ThreadStatus::Failed(_) => "Failed".into(),
            ThreadStatus::Closed(_) => "Stopped".into(),
        };
        let now = Utc::now();
        let mut left: Vec<AnyElement> = vec![
            h_flex()
                .gap_1()
                .child(
                    Icon::new(thread.harness.icon())
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(thread.harness.name())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        ];
        if let Some(quota) = self.quota(cx) {
            if let Some(plan) = quota.plan.clone() {
                left.push(footer_label(plan, Color::Accent));
            }
            for window in &quota.windows {
                left.push(footer_label(
                    usage::quota_text(window, now).into(),
                    quota_color(window.used_percent),
                ));
            }
            if let Some(credits) = quota.credits {
                left.push(footer_label(credits, Color::Muted));
            }
        }
        if thread.harness == Harness::Omp {
            if let Some((provider, _)) = thread.model_route() {
                left.push(footer_label(provider.to_string().into(), Color::Muted));
            }
            if let Some(status) = thread.omp.scheduling.loop_status() {
                left.push(footer_label(status.into(), Color::Accent));
            }
            if let Some(status) = thread.omp.scheduling.schedule_status(now) {
                left.push(footer_label(status.into(), Color::Accent));
            }
        }

        let branch_label: SharedString = self.branch.clone().unwrap_or_else(|| "Local".into());
        let mut right: Vec<AnyElement> = vec![
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::GitBranch)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(branch_label)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        ];
        if self.is_linked_worktree {
            right.push(footer_label("Worktree".into(), Color::Muted));
        }
        if matches!(thread.status, ThreadStatus::Working { .. }) {
            if let Some(rate) = thread.live_tokens_per_second() {
                right.push(
                    div()
                        .debug_selector(|| "footer-live-rate".into())
                        .child(footer_label(live_rate_label(rate).into(), Color::Muted))
                        .into_any_element(),
                );
            }
        } else if let Some(rate) = thread
            .last_turn
            .as_ref()
            .and_then(TurnStats::tokens_per_second)
        {
            right.push(
                div()
                    .debug_selector(|| "footer-turn-rate".into())
                    .child(footer_label(format_rate(rate).into(), Color::Muted))
                    .into_any_element(),
            );
        }
        if let Some(cost) = &thread.cost {
            right.push(footer_label(
                if cost.currency.eq_ignore_ascii_case("USD") {
                    format_cost(cost.amount).into()
                } else {
                    format!("{:.2} {}", cost.amount, cost.currency).into()
                },
                Color::Muted,
            ));
        }
        if let Some(credits) = thread.credits {
            right.push(footer_label(format_credits(credits).into(), Color::Muted));
        }
        right.push(footer_label(status, Color::Muted));

        h_flex()
            .id("session-footer")
            .debug_selector(|| "session-footer".into())
            .w_full()
            .min_w_0()
            .px_2()
            .gap_3()
            .justify_between()
            .flex_wrap()
            .child(dotted_row(left))
            .child(dotted_row(right))
            .into_any_element()
    }
}

impl ComposerArea {
    fn is_harness_panel_loading(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        match self.harness_panel {
            Some(HarnessPanel::Kiro(KiroTab::Knowledge)) => {
                thread.kiro().is_some_and(|kiro| kiro.knowledge.is_none())
            }
            Some(HarnessPanel::Kiro(_)) | None => false,
            Some(HarnessPanel::Omp(tab)) => {
                (thread.omp.loading && thread.omp.config.is_none())
                    || (tab == OmpTab::Tree && thread.omp.extension.tree_loading)
            }
        }
    }

    /// The open panel of the harness, or the closed one while it fades out.
    fn render_harness_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open_panel = self
            .kiro_tab
            .map(HarnessPanel::Kiro)
            .or(self.omp_tab.map(HarnessPanel::Omp));
        if open_panel.is_some() {
            if !self.harness_panel_presence.is_mounted() {
                self.harness_panel_scroll.set_offset(Point::default());
                self.harness_panel_gate = None;
            }
            self.harness_panel = open_panel;
        }
        self.harness_panel_presence
            .sync(open_panel.is_some(), SurfaceMotion::INLINE_CARD, cx);
        if !self.harness_panel_presence.is_mounted() {
            self.harness_panel = None;
        }
        let is_loading = self.is_harness_panel_loading(cx);
        self.harness_panel_loading.set_loading(is_loading, cx);
        let panel = match self.harness_panel? {
            HarnessPanel::Kiro(tab) => self.render_kiro_panel(tab, cx),
            HarnessPanel::Omp(tab) => self.render_omp_panel(tab, cx),
        }?;
        let gate = self
            .harness_panel_gate
            .get_or_insert_with(|| ReadyGate::new(cx));
        gate.reveal_when(!is_loading);
        let is_revealed = gate.is_revealed();
        Some(self.harness_panel_presence.present(
            "harness-panel",
            SurfaceMotion::INLINE_CARD,
            is_revealed,
            div().child(panel).hidden_until(is_revealed),
            cx,
        ))
    }

    /// Brings in the cards that were not there before. An answered card goes at once: what it
    /// asked is gone, and the next one may already stand in its place.
    fn present_cards(
        &mut self,
        cards: Vec<(ComposerCard, AnyElement)>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let is_first_frame = self.cards.is_none();
        let presences = self.cards.get_or_insert_default();
        presences.retain(|key, _| cards.iter().any(|(card, _)| card == key));
        cards
            .into_iter()
            .map(|(key, card)| {
                presences
                    .entry(key)
                    .or_insert_with(|| {
                        let mut presence = SurfacePresence::new();
                        if is_first_frame {
                            presence.show_at_once();
                        } else {
                            presence.show();
                        }
                        presence
                    })
                    .present("composer-card", SurfaceMotion::INLINE_CARD, true, card, cx)
            })
            .collect()
    }
}

impl Focusable for ComposerArea {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for ComposerArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let elicitations = self
            .elicitation_cards
            .iter()
            .map(|card| {
                (
                    ComposerCard::Elicitation(card.entity_id()),
                    card.clone().into_any_element(),
                )
            })
            .collect::<Vec<_>>();
        let with_key = |key: ComposerCard| move |card: AnyElement| (key, card);
        let cards = self
            .render_sign_in(cx)
            .map(with_key(ComposerCard::SignIn))
            .into_iter()
            .chain(
                self.render_permissions(window, cx)
                    .map(with_key(ComposerCard::Permissions)),
            )
            .chain(elicitations)
            .chain(
                self.render_activity_bar(cx)
                    .map(with_key(ComposerCard::Activity)),
            )
            .chain(
                self.render_kiro_status(cx)
                    .map(with_key(ComposerCard::KiroStatus)),
            )
            .chain(
                self.render_omp_status(cx)
                    .map(with_key(ComposerCard::OmpStatus)),
            )
            .collect::<Vec<_>>();
        let mut cards = self.present_cards(cards, cx);
        let mut leaving_panel = None;
        if let Some(panel) = self.render_harness_panel(cx) {
            if self.harness_panel_presence.is_shown() {
                cards.push(panel);
            } else {
                leaving_panel = Some(panel);
            }
        }
        let is_searching = self
            .suggestions
            .as_ref()
            .is_some_and(|suggestions| suggestions.searching);
        self.suggestions_loading.set_loading(is_searching, cx);
        let suggestions = self.render_suggestions(cx);
        let composer = self.render_composer(cx);
        let footer = self.render_footer(cx);
        v_flex()
            .w_full()
            .min_w_0()
            .max_h(self.max_height.get())
            .items_stretch()
            .relative()
            .block_mouse_except_scroll()
            .child(transcript_edge())
            .child(
                v_flex()
                    .relative()
                    .mx_auto()
                    .w_full()
                    .min_w_0()
                    .min_h_0()
                    .max_w(px(TIMELINE_WIDTH))
                    .px_4()
                    .pt(TRANSCRIPT_FADE_HEIGHT)
                    .pb_2()
                    .gap_2()
                    .debug_selector(|| "thread-composer-column".into())
                    .when(!cards.is_empty(), |this| {
                        // The composer always stays in sight: cards that would push it out
                        // scroll instead.
                        this.child(
                            v_flex()
                                .id("thread-composer-cards")
                                .debug_selector(|| "thread-composer-cards".into())
                                .w_full()
                                .min_w_0()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.cards_scroll)
                                .gap_2()
                                .children(
                                    cards.into_iter().map(|card| {
                                        div().flex_none().w_full().min_w_0().child(card)
                                    }),
                                ),
                        )
                    })
                    .children(suggestions.map(|suggestions| v_flex().min_h_0().child(suggestions)))
                    .child(div().relative().flex_none().child(composer).children(
                        leaving_panel.map(|panel| {
                            // Closed, it has no room of its own any more: it fades out where
                            // it stood, over the transcript.
                            deferred(
                                div()
                                    .absolute()
                                    .left_0()
                                    .bottom(relative(1.))
                                    .w_full()
                                    .pb_2()
                                    .child(panel),
                            )
                        }),
                    ))
                    .child(div().flex_none().child(footer)),
            )
    }
}

/// The fade behind the composer: the timeline's last lines dissolve into the island as they
/// scroll under it, so the cards, the gaps between them and the footer stay readable, as
/// macOS 26 fades content under a bottom bar.
fn transcript_edge() -> impl IntoElement {
    let step_height = TRANSCRIPT_FADE_HEIGHT / TRANSCRIPT_FADE_STEPS as f32;
    div()
        .absolute()
        .inset_0()
        .children((0..TRANSCRIPT_FADE_STEPS).map(move |step| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(step_height * step as f32)
                .h(step_height)
                .child(ui::fading_island_cover_layer(
                    (step + 1) as f32 / (TRANSCRIPT_FADE_STEPS + 1) as f32,
                ))
        }))
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(TRANSCRIPT_FADE_HEIGHT)
                .bottom_0()
                .child(ui::island_cover_layer()),
        )
}

fn find_option<'a>(thread: &'a AgentThread, id: &str) -> Option<&'a ThreadOption> {
    thread.options.iter().find(|option| option.id == id)
}

fn option_trigger(id: &'static str, label: SharedString) -> Button {
    Button::new(id, label)
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Compact)
        .truncate(true)
        .end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
}

fn option_menu(
    thread: &WeakEntity<AgentThread>,
    option_id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ContextMenu>> {
    let option = thread
        .read_with(cx, |thread, _| find_option(thread, option_id).cloned())
        .ok()
        .flatten()?;
    let thread = thread.clone();
    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
        let mut group = None;
        for choice in option.choices {
            if choice.group.is_some() && choice.group != group {
                if group.is_some() {
                    menu = menu.separator();
                }
                group = choice.group.clone();
                if let Some(group) = &group {
                    menu = menu.header(group.clone());
                }
            }
            let thread = thread.clone();
            let option_id = option.id.clone();
            let is_current = choice.value == option.current;
            menu = menu.toggleable_entry(
                choice.name,
                is_current,
                ui::IconPosition::Start,
                None,
                move |_, cx| {
                    thread
                        .update(cx, |thread, cx| {
                            thread.set_option(&option_id, choice.value.clone(), cx)
                        })
                        .ok();
                },
            );
        }
        menu
    }))
}

fn footer_label(text: SharedString, color: Color) -> AnyElement {
    Label::new(text)
        .size(LabelSize::Small)
        .color(color)
        .truncate()
        .into_any_element()
}

/// omp's colours for a subscription window: calm, then a warning past half,
/// then an error close to the limit.
fn quota_color(used_percent: f32) -> Color {
    if used_percent >= 80. {
        Color::Error
    } else if used_percent >= 50. {
        Color::Warning
    } else {
        Color::Muted
    }
}

fn dotted_row(items: Vec<AnyElement>) -> impl IntoElement {
    let count = items.len();
    h_flex()
        .min_w_0()
        .gap_1()
        .flex_wrap()
        .children(
            items
                .into_iter()
                .enumerate()
                .flat_map(move |(index, item)| {
                    let separator = (index + 1 < count).then(|| {
                        Label::new("·")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .into_any_element()
                    });
                    std::iter::once(item).chain(separator)
                }),
        )
}

/// Paints the words `harness` acts on in `editor`, the way its terminal does, and returns the
/// colour layers now in use so the next call can clear the ones a change left unused.
pub(crate) fn paint_keywords(
    editor: &Entity<Editor>,
    harness: Harness,
    previous_stops: Vec<usize>,
    cx: &mut App,
) -> Vec<usize> {
    let mut painted_stops = Vec::new();
    editor.update(cx, |editor, cx| {
        let text = editor.text(cx);
        let letters = keywords::keyword_letters(harness, &text);
        let snapshot = editor.buffer().read(cx).snapshot(cx);
        let mut by_stop: Vec<(usize, gpui::Hsla, Vec<Range<editor::Anchor>>)> = Vec::new();
        for letter in letters {
            let range = snapshot.anchor_after(MultiBufferOffset(letter.range.start))
                ..snapshot.anchor_before(MultiBufferOffset(letter.range.end));
            match by_stop.iter_mut().find(|(stop, _, _)| *stop == letter.stop) {
                Some((_, _, ranges)) => ranges.push(range),
                None => by_stop.push((letter.stop, letter.color, vec![range])),
            }
        }
        for (stop, color, ranges) in by_stop {
            editor.highlight_text(
                keyword_highlight_key(stop),
                ranges,
                HighlightStyle {
                    color: Some(color),
                    ..HighlightStyle::default()
                },
                cx,
            );
            painted_stops.push(stop);
        }
        for stop in previous_stops {
            if !painted_stops.contains(&stop) {
                editor.clear_highlights(keyword_highlight_key(stop), cx);
            }
        }
    });
    painted_stops
}

/// The composer never shows a console, so the console's numbered highlight
/// layers give each keyword colour a layer of its own.
fn keyword_highlight_key(stop: usize) -> HighlightKey {
    HighlightKey::ConsoleAnsiHighlight(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_colours_warn_past_half_and_alarm_near_the_limit() {
        assert_eq!(quota_color(0.), Color::Muted);
        assert_eq!(quota_color(49.9), Color::Muted);
        assert_eq!(quota_color(50.), Color::Warning);
        assert_eq!(quota_color(79.9), Color::Warning);
        assert_eq!(quota_color(80.), Color::Error);
        assert_eq!(quota_color(150.), Color::Error);
        assert_eq!(quota_color(f32::NAN), Color::Muted);
    }

    #[test]
    fn each_keyword_colour_gets_its_own_highlight_layer() {
        assert_ne!(keyword_highlight_key(0), keyword_highlight_key(1));
        assert_eq!(keyword_highlight_key(3), keyword_highlight_key(3));
    }
}
