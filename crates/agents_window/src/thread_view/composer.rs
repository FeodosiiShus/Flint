//! What floats over the end of the transcript: the box to answer the agent in, what the agent
//! waits on above it, and the session's numbers below it. It is a view of its own, so typing
//! draws nothing of the transcript, and the transcript growing nothing of it.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::PlanEntryStatus;
use chrono::Utc;
use editor::{Editor, EditorEvent, HighlightKey, MultiBufferOffset};
use gpui::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, ExternalPaths, FocusHandle,
    Focusable, HighlightStyle, Hsla, Pixels, Point, Rems, ScrollHandle, SharedString, Subscription,
    Task, TextRun, UniformListScrollHandle, WeakEntity, Window, deferred, px, rems,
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
    attachments::{
        Incoming, PastedImage, accept_file_drops, attached_images_strip, image_marker,
        images_still_marked, next_image_number, without_markers,
    },
    child_session_view::SubagentClocks,
    elicitation_card::{ElicitationCard, request_header, request_inset},
    format::{
        format_cost, format_credits, format_duration, format_tokens, live_rate_label,
        turn_rate_label,
    },
    model_hub::ModelHub,
    model_picker::{ModelPickerDelegate, model_button_label},
    named,
    omp_panel::OmpTab,
    permission_prompts::{PermissionPrompts, is_in_transcript},
    prompt_history::{Recall, RecalledPrompt},
    session_controls::SessionPickerDelegate,
    suggestions::{EarlyKey, SuggestionKind, Suggestions},
    timeline::EntryKey,
    tool_body::{ToolCache, ToolLook, render_sections},
};
use crate::{
    COMPOSER_CONTROL_RADIUS, SendMessage, StopTurn, composer_card,
    harness::Harness,
    shell_environment,
    text_style::{AgentText, text_field},
    thread::{
        AgentThread, OptionCategory, PendingPermission, PlanItem, ThreadEvent, ThreadOption,
        ThreadStatus,
        elicitation::ElicitationResponse,
        keywords,
        kiro::{self, KiroTab},
        mentions::FileIndex,
        message_queue::UserMessage,
    },
    usage::{self, UsageMonitor, UsageReport, UsageState},
};

const TRANSCRIPT_FADE_HEIGHT: Pixels = px(24.);
const TRANSCRIPT_FADE_STEPS: usize = 12;

const CONTEXT_RING_SIZE: Pixels = px(16.);
const SHORT_PLACEHOLDER: &str = "Send follow-up…";
const COMPOSER_CONTROL_WIDTH: Rems = rems(1.75);
const MIN_OPTION_WIDTH: Rems = rems(3.5);
const TRAILING_CONTROLS: usize = 3;
const FOOTER_ICON_WIDTH: Rems = rems(1.);
const FOOTER_SEPARATOR_GAPS: Rems = rems(0.5);
const FOOTER_BRANCH_WIDTH: Rems = rems(6.);
/// From here on the agent soon has to forget something.
const NEARLY_FULL_CONTEXT_PERCENT: f32 = 85.;

/// While text only streams into the transcript, the numbers under the composer are drawn again this often.
const STREAMING_REFRESH: Duration = Duration::from_millis(250);

pub(crate) enum ComposerEvent {
    /// Something was sent, so the end of the transcript is what to look at.
    Sent,
    /// The changes are to be reviewed, starting with the given file.
    ShowChanges(Option<PathBuf>),
    /// The file is to be opened in the review panel.
    OpenFile(PathBuf),
    /// The file is to be opened in Flint.
    OpenInFlint(PathBuf),
    /// The tool call with this id is to be scrolled to.
    ShowTool(SharedString),
    ToggleSubagent(EntryKey),
    OpenTerminal,
}

/// What the user wrote in the composer and has not sent.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct ComposerDraft {
    pub(crate) text: String,
    pub(crate) images: Vec<PastedImage>,
}

impl ComposerDraft {
    pub(crate) fn new(text: String, images: Vec<PastedImage>) -> Self {
        Self { text, images }
    }

    /// The text for where the images do not go along, without their places in it.
    pub(crate) fn text_without_images(&self) -> String {
        without_markers(&self.text, &self.images)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Puts `later` below this text. The numbers of its images go on after the ones here.
    pub(crate) fn append(&mut self, mut later: Self) {
        if later.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = later;
            return;
        }
        let taken = next_image_number(&self.images) - 1;
        if taken > 0 {
            // From the last one on, so that no new number is taken for an old one.
            for pasted in later.images.iter_mut().rev() {
                let marker = image_marker(pasted.number);
                pasted.number += taken;
                later.text = later.text.replace(&marker, &image_marker(pasted.number));
            }
        }
        self.text = format!("{}\n\n{}", self.text.trim_end(), later.text);
        self.images.append(&mut later.images);
    }
}

impl From<UserMessage> for ComposerDraft {
    fn from(message: UserMessage) -> Self {
        let numbers = message
            .text
            .split("[Image #")
            .skip(1)
            .filter_map(|rest| rest.split_once(']')?.0.parse::<usize>().ok())
            .collect::<BTreeSet<_>>();
        // A message holds its images in the order of their numbers.
        let images = numbers
            .into_iter()
            .zip(message.images)
            .map(|(number, image)| PastedImage { number, image })
            .collect();
        Self::new(message.text.to_string(), images)
    }
}

impl From<String> for ComposerDraft {
    fn from(text: String) -> Self {
        Self::new(text, Vec::new())
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FooterRank {
    Status,
    Branch,
    Harness,
    Schedule,
    Quota,
    Cost,
    Rate,
    Worktree,
    // Known later than the others, so these give way to all of them.
    Plan,
    Credits,
    Provider,
}

const USAGE_PROBLEM_SELECTOR: &str = "footer-usage-problem";
/// An invisible part as wide as limits get. It keeps their place until they are
/// known, so that in a narrow window they neither push others out nor let them
/// in.
const USAGE_PENDING_SELECTOR: &str = "footer-usage-pending";
const USAGE_PENDING_TEXT: &str = "5h 100% (4h 59m) · 7d 100% (6d 23h)";

struct FooterPart {
    rank: FooterRank,
    selector: &'static str,
    icon: Option<IconName>,
    text: SharedString,
    color: Color,
    is_trailing: bool,
    tooltip: Option<SharedString>,
}

pub(crate) struct ComposerArea {
    pub(super) thread: Entity<AgentThread>,
    pub(super) composer: Entity<Editor>,
    width: Rc<Cell<Pixels>>,
    placeholder_shortened: bool,
    placeholder_shown: &'static str,
    pub(super) settled_plan: Vec<PlanItem>,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    /// Subscription numbers of harnesses that report them outside the
    /// session; omp's come from the session itself.
    pub(super) usage: Entity<UsageMonitor>,
    /// How much of the conversation's height the composer and the cards above it may take.
    max_height: Rc<Cell<Pixels>>,
    pub(super) cards_scroll: ScrollHandle,
    pub(super) history_menu: PopoverMenuHandle<Picker<SessionPickerDelegate>>,
    pub(super) model_menu: PopoverMenuHandle<Picker<ModelPickerDelegate>>,
    pub(super) effort_menu: PopoverMenuHandle<ContextMenu>,
    pub(super) model_hub: Option<(Entity<ModelHub>, Subscription)>,
    pub(super) pasted_images: Vec<PastedImage>,
    pub(super) prefill_draft: Option<ComposerDraft>,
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
    pub(super) sections_opened_beside_question: HashSet<ActivitySection>,
    pub(super) section_scrolls: RefCell<HashMap<ActivitySection, ScrollHandle>>,
    pub(super) subagent_clocks: SubagentClocks,
    pub(super) opened_subagent: Option<EntryKey>,
    /// The box a waiting message is changed in.
    pub(super) queued_edit: Option<(Entity<Editor>, Subscription)>,
    pub(super) queued_edit_images: Vec<PastedImage>,
    /// The earlier prompt that Up and Down brought into the composer.
    pub(super) recalled: Option<RecalledPrompt>,
    /// Drafts older than the one in the composer, most recent first.
    pub(super) below_drafts: Vec<ComposerDraft>,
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
        subagent_clocks: SubagentClocks,
        max_height: Rc<Cell<Pixels>>,
        width: Rc<Cell<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder(thread.read(cx).harness);
        let composer = cx.new(|cx| {
            let mut editor = Editor::auto_height(1, 10, window, cx);
            editor.set_placeholder_text(placeholder, window, cx);
            editor
        });
        let subscriptions = vec![
            cx.observe_in(&thread, window, |this, thread, window, cx| {
                this.take_requested_kiro_tab(cx);
                if !thread.read(cx).status.is_running() {
                    this.settle_plan(cx);
                }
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
                this.choose_usage_source(cx);
                cx.notify();
            }),
            cx.subscribe(&thread, |this, _, event, cx| this.follow_thread(event, cx)),
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &EditorEvent, window, cx| match event {
                    EditorEvent::BufferEdited => {
                        if this.prefill_draft.is_some()
                            && this.composer.read(cx).text(cx).is_empty()
                        {
                            let draft = this.prefill_draft.take().unwrap_or_default();
                            cx.defer_in(window, move |this, window, cx| {
                                this.restore_draft(draft, window, cx);
                            });
                        }
                        this.paint_keywords(cx);
                        this.update_suggestions(cx);
                    }
                    EditorEvent::SelectionsChanged { .. } => this.update_suggestions(cx),
                    _ => {}
                },
            ),
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe(&permission_prompts, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            thread,
            composer,
            width,
            placeholder_shortened: false,
            placeholder_shown: placeholder,
            settled_plan: Vec::new(),
            branch,
            is_linked_worktree,
            usage,
            max_height,
            cards_scroll: ScrollHandle::new(),
            history_menu: PopoverMenuHandle::default(),
            model_menu: PopoverMenuHandle::default(),
            effort_menu: PopoverMenuHandle::default(),
            model_hub: None,
            pasted_images: Vec::new(),
            prefill_draft: None,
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
            sections_opened_beside_question: HashSet::default(),
            section_scrolls: RefCell::default(),
            subagent_clocks,
            opened_subagent: None,
            queued_edit: None,
            queued_edit_images: Vec::new(),
            recalled: None,
            below_drafts: Vec::new(),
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
        this.choose_usage_source(cx);
        if !this.thread.read(cx).status.is_running() {
            this.settle_plan(cx);
        }
        this
    }

    fn settle_plan(&mut self, cx: &App) {
        let plan = &self.thread.read(cx).plan;
        let is_finished = !plan.is_empty()
            && plan
                .iter()
                .all(|item| item.status == PlanEntryStatus::Completed);
        if is_finished && *plan != self.settled_plan {
            self.settled_plan = plan.clone();
        }
    }

    fn column_width(&self, window: &Window) -> Option<Pixels> {
        let width = self.width.get();
        (width > px(0.))
            .then(|| width.min(px(TIMELINE_WIDTH)) - rems(2.).to_pixels(window.rem_size()))
    }

    fn fit_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(column) = self.column_width(window) else {
            return;
        };
        let full = {
            let thread = self.thread.read(cx);
            thread
                .message_placeholder()
                .unwrap_or_else(|| placeholder(thread.harness))
        };
        let room = column - rems(1.5).to_pixels(window.rem_size());
        let is_cut = text_width(SharedString::new_static(full), AgentText::Body, window, cx) > room;
        let shown = if is_cut { SHORT_PLACEHOLDER } else { full };
        if is_cut == self.placeholder_shortened && shown == self.placeholder_shown {
            return;
        }
        self.placeholder_shortened = is_cut;
        self.placeholder_shown = shown;
        self.composer.update(cx, |editor, cx| {
            editor.set_placeholder_text(shown, window, cx)
        });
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
        if let Some(draft) = &self.prefill_draft {
            let text = self.composer.read(cx).text(cx);
            // A command of Kiro's panel is not kept, but a message typed over it is.
            if text.starts_with('/') {
                return draft.clone();
            }
            let mut typed = ComposerDraft {
                text,
                images: self.pasted_images.clone(),
            };
            typed.append(draft.clone());
            return typed;
        }
        if let Some(draft) = self.draft_behind_recalled_prompt(cx) {
            let mut draft = draft.clone();
            if let Some(recalled) = &self.recalled {
                for later in recalled.drafts.iter().skip(1) {
                    draft.append(later.clone());
                }
            }
            return draft;
        }
        let mut draft = ComposerDraft {
            text: self.composer.read(cx).text(cx),
            images: self.pasted_images.clone(),
        };
        let later = match &self.recalled {
            Some(recalled) => recalled.drafts.iter().collect::<Vec<_>>(),
            None => self.below_drafts.iter().collect(),
        };
        for later in later {
            draft.append(later.clone());
        }
        draft
    }

    /// Everything the user wrote here that no agent took, in the order it would go out.
    pub(crate) fn unsent(&self, cx: &App) -> ComposerDraft {
        let thread = self.thread.read(cx);
        let queue = thread.queue();
        let mut unsent = ComposerDraft::default();
        for message in thread.untaken_messages() {
            unsent.append(message.into());
        }
        for queued in queue.iter() {
            let changed = self
                .changed_message(cx)
                .filter(|_| queue.edited() == Some(queued.id));
            unsent.append(changed.unwrap_or_else(|| queued.message.clone()).into());
        }
        unsent.append(self.draft(cx));
        unsent
    }

    pub(crate) fn restore_draft(
        &mut self,
        draft: ComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recalled = None;
        self.prefill_draft = None;
        self.below_drafts.clear();
        self.pasted_images = draft.images;
        self.composer.update(cx, |editor, cx| {
            editor.set_text(draft.text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        cx.notify();
    }

    /// Draws the composer again for what the thread only tells with an event: at once for what it
    /// shows, and a few times a second for the numbers that follow the transcript.
    fn follow_thread(&mut self, event: &ThreadEvent, cx: &mut Context<Self>) {
        match event {
            ThreadEvent::NewEntry(_)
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
            ThreadEvent::TurnFinished => self.settle_plan(cx),
            // A notification comes with these.
            ThreadEvent::MessageSent
            | ThreadEvent::SessionChanged { .. }
            | ThreadEvent::StatusChanged
            | ThreadEvent::TitleChanged
            | ThreadEvent::SpawnSession { .. }
            | ThreadEvent::SubagentRanCommand => {}
        }
    }

    /// Whether something above the composer is made of the transcript's entries.
    fn shows_entries(&self, cx: &App) -> bool {
        !self.thread.read(cx).permissions.is_empty() || self.kiro_tab == Some(KiroTab::Rewind)
    }

    /// Draws the clocks of a running turn and of subagents again.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        if matches!(thread.status, ThreadStatus::Working { .. }) || thread.children.any_running() {
            cx.notify();
        }
    }

    pub(crate) fn set_branch(&mut self, branch: Option<SharedString>, cx: &mut Context<Self>) {
        self.branch = branch;
        cx.notify();
    }

    pub(super) fn set_opened_subagent(&mut self, key: Option<EntryKey>, cx: &mut Context<Self>) {
        self.opened_subagent = key;
        cx.notify();
    }

    pub(super) fn send_message(
        &mut self,
        _: &SendMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Held down, Enter would choose a suggestion and then send it.
        if !window.last_input_was_key_repeat() {
            self.send_or_accept_suggestion(window, cx);
        }
    }

    pub(crate) fn send_or_accept_suggestion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.wait_for_files(EarlyKey::Enter, window, cx) {
            return;
        }
        if self.has_open_suggestions(cx) && self.enter_takes_suggestion() {
            self.choose_selected_suggestion(window, cx);
            return;
        }
        self.send_composer_text(window, cx);
    }

    pub(super) fn pick_option_number(
        &self,
        digit: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(card) = self.elicitation_cards.first().cloned() else {
            return false;
        };
        card.update(cx, |card, cx| card.choose_number(digit, window, cx))
    }

    /// What is typed in the answer to a question, when the keyboard is there.
    pub(super) fn focused_answer(&self, window: &Window, cx: &App) -> Option<String> {
        self.elicitation_cards
            .first()?
            .read(cx)
            .focused_answer(window, cx)
            .map(|(_, text)| text)
    }

    fn press_enter_on_card(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.elicitation_cards.first().cloned() {
            card.update(cx, |card, cx| card.press_enter(window, cx));
        }
    }

    fn send_composer_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        self.suggestions = None;
        let text = self.composer.read(cx).text(cx);
        if text.trim().is_empty() {
            self.press_enter_on_card(window, cx);
            return;
        }
        if self.run_chooser_command(&text, window, cx) {
            self.finish_send(window, cx);
            return;
        }
        let consumed = self.run_kiro_view_command(&text, window, cx)
            || self.run_flint_command(&text, window, cx);
        if !consumed {
            let answer = {
                let thread = self.thread.read(cx);
                if thread.message_refuses_request() {
                    None
                } else {
                    thread.message_text_answer(&text)
                }
            };
            if let Some((request_id, answer)) = answer {
                match answer {
                    Ok(content) => {
                        self.pasted_images.clear();
                        self.thread.update(cx, |thread, cx| {
                            thread.answer_elicitation(
                                &request_id,
                                ElicitationResponse::Accept(content),
                                cx,
                            )
                        });
                        self.finish_send(window, cx);
                        cx.emit(ComposerEvent::Sent);
                    }
                    Err(error) => {
                        let card = self
                            .elicitation_cards
                            .iter()
                            .find(|card| card.read(cx).request_id() == &request_id)
                            .cloned();
                        if let Some(card) = card {
                            card.update(cx, |card, cx| {
                                card.error = Some(error.into());
                                cx.notify();
                            });
                        }
                    }
                }
                return;
            }
        }
        if consumed {
            self.pasted_images.clear();
        } else {
            let images = self.take_pasted_images(&text);
            self.thread.update(cx, |thread, cx| {
                thread.attach_images(images);
                thread.send(text, cx)
            });
        }
        self.finish_send(window, cx);
        cx.emit(ComposerEvent::Sent);
    }

    /// Empties the message field for what the user had not sent when an earlier prompt or a command
    /// took its place.
    fn finish_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self.prefill_draft.take() {
            self.restore_draft(draft, window, cx);
            return;
        }
        let mut unsent = match self.recalled.take() {
            Some(recalled) => recalled.drafts,
            None => std::mem::take(&mut self.below_drafts),
        };
        unsent.retain(|draft| !draft.text.trim().is_empty());
        self.clear_composer(window, cx);
        if !unsent.is_empty() {
            let draft = unsent.remove(0);
            self.restore_draft(draft, window, cx);
            self.below_drafts = unsent;
        }
    }

    pub(super) fn clear_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recalled = None;
        self.below_drafts.clear();
        self.composer
            .update(cx, |editor, cx| editor.set_text("", window, cx));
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
        if self.close_suggestions(cx) {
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
                let show = tool_id.map(|tool_id| {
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
                    .into_any_element()
                });
                let title = div()
                    .w_full()
                    .min_w_0()
                    .child(Label::new(permission.title.clone()).weight(gpui::FontWeight::MEDIUM));
                composer_card(cx)
                    .debug_selector(move || format!("permission-card-{index}"))
                    .overflow_hidden()
                    .border_1()
                    .border_color(cx.theme().status().warning_border)
                    .child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .p_3()
                            .gap_3()
                            .child(request_header(
                                IconName::Warning,
                                Color::Warning,
                                title,
                                PermissionPrompts::asked_by(thread, permission),
                                show,
                                cx,
                            ))
                            .children(
                                self.render_permission_details(index, permission, window, cx),
                            ),
                    )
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
    /// command.
    fn render_permission_details(
        &self,
        index: usize,
        permission: &PendingPermission,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let sections = thread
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
            .filter(|sections| !sections.is_empty())?;
        let scroll = self.permission_prompts.read(cx).details_scroll(permission);
        Some(
            request_inset(("permission-details", index), &scroll, cx)
                .debug_selector(move || format!("permission-details-{index}"))
                .children(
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
        if let Some(model) = thread.stored_model() {
            // The agent has to run before another one can be chosen.
            let label = model_button_label(&model.choices, &model.current).text();
            return vec![
                div()
                    .min_w_0()
                    .debug_selector(|| "stored-model".into())
                    .child(option_trigger("stored-model", label).disabled(true))
                    .into_any_element(),
            ];
        }
        let is_kiro = thread.harness == Harness::KiroCli;
        let mut options = thread
            .options
            .iter()
            .filter(|option| {
                // One model is a choice too when the session runs one that is not offered.
                let runs_unoffered_model = thread.harness == Harness::Omp
                    && option.category == OptionCategory::Model
                    && !option.choices.is_empty()
                    && !option
                        .choices
                        .iter()
                        .any(|choice| choice.value == option.current);
                option.choices.len() > 1 || runs_unoffered_model
            })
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
            .min_w_0()
            .debug_selector(move || selector.to_string())
            .child(
                PopoverMenu::new(id)
                    .when(option.category == OptionCategory::Thinking, |menu| {
                        menu.with_handle(self.effort_menu.clone())
                    })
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
                    .with_handle(self.model_menu.clone())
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

    /// Whether what is typed waits for the turn to end when it is sent now.
    fn sending_queues(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        if !thread.status.is_running() {
            return false;
        }
        let text = self.composer.read(cx).text(cx);
        let images = images_still_marked(self.pasted_images.clone(), &text);
        thread.would_queue(&UserMessage {
            text: text.trim().to_string().into(),
            images,
        })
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
                        .bg_color(context_ring_track(cx))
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

    fn render_composer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let options = self.render_options(cx);
        let kiro_button = self.render_kiro_button(cx);
        let omp_button = self.render_omp_button(cx);
        let actions = self.render_actions(cx);
        let controls = self
            .render_history_button(cx)
            .into_iter()
            .chain(kiro_button.map(IntoElement::into_any_element))
            .chain(omp_button.map(IntoElement::into_any_element))
            .chain(Some(self.render_attach_button(cx)))
            .collect::<Vec<_>>();
        let rem_size = window.rem_size();
        let room = self
            .column_width(window)
            .map(|column| column - rems(1.).to_pixels(rem_size));
        let options_width = MIN_OPTION_WIDTH.to_pixels(rem_size) * options.len() as f32;
        let controls_width = COMPOSER_CONTROL_WIDTH.to_pixels(rem_size)
            * (controls.len() + TRAILING_CONTROLS) as f32;
        let stacks_options =
            !options.is_empty() && room.is_some_and(|room| controls_width + options_width > room);
        let wraps_options = room.is_some_and(|room| options_width > room);
        let options = h_flex()
            .debug_selector(|| "composer-options".into())
            .min_w_0()
            .items_center()
            .gap_0p5()
            .children(options);
        let controls = h_flex().gap_1().min_w_0().items_center().children(controls);
        let context_usage = self.render_context_usage(cx);
        let toolbar = if stacks_options {
            v_flex()
                .min_w_0()
                .gap_1()
                .child(
                    options
                        .w_full()
                        .when(wraps_options, |options| options.flex_wrap()),
                )
                .child(
                    controls
                        .child(div().flex_1())
                        .children(context_usage)
                        .child(actions),
                )
        } else {
            controls
                .child(options.flex_1())
                .children(context_usage)
                .child(actions)
        };
        let card = composer_card(cx)
            .debug_selector(|| "thread-composer".into())
            .key_context("AgentComposer")
            .on_action(cx.listener(Self::send_message))
            .on_action(cx.listener(Self::cycle_mode))
            // Before the editor moves its cursor: the keys walk an open list.
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.move_suggestion(-1, cx) || this.recall_prompt(Recall::Earlier, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.move_suggestion(1, cx) || this.recall_prompt(Recall::Later, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Paste, window, cx| {
                if this.paste_attachments(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &editor::actions::Tab, window, cx| {
                if this.wait_for_files(EarlyKey::Tab, window, cx) {
                    cx.stop_propagation();
                } else if this.has_open_suggestions(cx) {
                    this.accept_open_suggestion(window, cx);
                    cx.stop_propagation();
                }
            }))
            .gap_1()
            .p_2()
            .children(
                attached_images_strip(&self.pasted_images, &self.composer, cx)
                    .map(|strip| strip.px_1()),
            )
            .child(
                div()
                    .px_1()
                    .child(text_field(&self.composer, AgentText::Body, cx)),
            )
            .child(toolbar);
        accept_file_drops(
            card,
            cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.attach(Incoming::Files(paths.paths().to_vec()), window, cx)
            }),
        )
        .into_any_element()
    }

    /// Has the numbers read with the harness's own sign-in when its agent does
    /// not tell them.
    fn choose_usage_source(&self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        if thread.features.quota == Some(false) {
            let harness = thread.harness;
            self.usage
                .update(cx, |usage, cx| usage.read_from_sign_in(harness, cx));
        }
    }

    /// The subscription numbers for the model the session runs: the agent's own
    /// report, for omp the one of the model's provider, or the harness's
    /// sign-in otherwise.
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
        if thread.features.quota == Some(true) {
            // The plan is known earlier, but it stands before the numbers and
            // would show on its own first.
            let pools = &thread.agent_quota.as_ref()?.pools;
            return Some(UsageReport {
                plan: thread.agent_plan.clone(),
                ..usage::agent_usage(pools)
            });
        }
        match self.usage.read(cx).state(thread.harness) {
            UsageState::Ready(report) | UsageState::Stale { report, .. } => Some(report.clone()),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn footer_status(&self, cx: &App) -> Option<SharedString> {
        self.footer_parts(cx)
            .into_iter()
            .find(|part| part.selector == "footer-status")
            .map(|part| part.text)
    }

    /// Reads like omp's status line: what runs and what is left of the
    /// subscription on the left, what the session holds and spent on the right.
    fn footer_parts(&self, cx: &App) -> Vec<FooterPart> {
        let thread = self.thread.read(cx);
        let status: SharedString = match &thread.status {
            ThreadStatus::Starting
                if !thread.has_agent_command() && shell_environment::is_slow(cx) =>
            {
                "Waiting for your shell to start…".into()
            }
            ThreadStatus::Starting => format!("Starting {}…", thread.harness.name()).into(),
            ThreadStatus::Idle if thread.last_turn_failed() => "Last turn failed".into(),
            ThreadStatus::Idle => "Ready".into(),
            ThreadStatus::Working { .. } if thread.is_stopping() => "Stopping…".into(),
            ThreadStatus::Working { since } => {
                format!("Working {}", format_duration(since.elapsed())).into()
            }
            ThreadStatus::NeedsApproval if thread.awaits_answer() => "Waiting for an answer".into(),
            ThreadStatus::NeedsApproval => "Waiting for approval".into(),
            ThreadStatus::Failed(_) => "Failed".into(),
            ThreadStatus::Closed(_) => "Stopped".into(),
        };
        let now = Utc::now();
        let mut parts = Vec::new();
        let agent_quota = thread
            .agent_quota
            .as_ref()
            .filter(|_| thread.features.quota == Some(true));
        let usage_problem = if thread.features.quota != Some(true)
            && thread.harness != Harness::Omp
            && let UsageState::Unavailable(reason) = self.usage.read(cx).state(thread.harness)
        {
            Some(reason.clone())
        } else {
            None
        };
        let stale: Option<(SharedString, Option<SharedString>)> = if thread.harness == Harness::Omp
        {
            thread.quota_reports_stale.then(|| {
                (
                    usage::stale_text(thread.quota_reports_time, chrono::Local::now()).into(),
                    None,
                )
            })
        } else if thread.features.quota == Some(true) {
            thread
                .agent_quota
                .as_ref()
                .filter(|quota| quota.is_stale)
                .map(|_| {
                    (
                        usage::stale_text(thread.agent_quota_time, chrono::Local::now()).into(),
                        None,
                    )
                })
        } else if let UsageState::Stale { reason, .. } = self.usage.read(cx).state(thread.harness) {
            Some((
                usage::stale_text(
                    self.usage.read(cx).answered_at(thread.harness),
                    chrono::Local::now(),
                )
                .into(),
                Some(reason.clone()),
            ))
        } else {
            None
        };
        let stale_text = stale.as_ref().map(|(text, _)| text.clone());
        let stale_tooltip = stale.as_ref().and_then(|(_, reason)| reason.clone());
        let mut leading = |rank, selector, icon, text: SharedString, color| {
            parts.push(FooterPart {
                rank,
                selector,
                icon,
                text,
                color,
                is_trailing: false,
                tooltip: usage_problem
                    .clone()
                    .filter(|_| selector == USAGE_PROBLEM_SELECTOR)
                    .or_else(|| {
                        stale_tooltip
                            .clone()
                            .filter(|_| selector == "footer-usage-stale")
                    }),
            })
        };
        leading(
            FooterRank::Harness,
            "footer-harness",
            Some(thread.harness.icon()),
            thread.harness.name().into(),
            Color::Muted,
        );
        if let Some(quota) = self.quota(cx) {
            if let Some(plan) = quota.plan.clone() {
                leading(FooterRank::Plan, "footer-plan", None, plan, Color::Accent);
            }
            for window in &quota.windows {
                leading(
                    FooterRank::Quota,
                    "footer-quota",
                    None,
                    usage::quota_text(window, now).into(),
                    quota_color(window.used_percent),
                );
            }
            if agent_quota.is_some() && quota.windows.is_empty() && quota.credits.is_none() {
                leading(
                    FooterRank::Quota,
                    "footer-no-usage",
                    None,
                    "No usage data".into(),
                    Color::Muted,
                );
            }
            if let Some(credits) = quota.credits {
                leading(
                    FooterRank::Credits,
                    "footer-quota-credits",
                    None,
                    credits,
                    Color::Muted,
                );
            }
            if let Some(stale_text) = stale_text {
                leading(
                    FooterRank::Quota,
                    "footer-usage-stale",
                    None,
                    stale_text,
                    Color::Muted,
                );
            }
        } else if usage_problem.is_some() {
            leading(
                FooterRank::Quota,
                USAGE_PROBLEM_SELECTOR,
                None,
                "Usage unavailable".into(),
                Color::Muted,
            );
        } else if thread.harness != Harness::Omp {
            leading(
                FooterRank::Quota,
                USAGE_PENDING_SELECTOR,
                None,
                USAGE_PENDING_TEXT.into(),
                Color::Muted,
            );
        }
        if thread.harness == Harness::Omp {
            if let Some((provider, _)) = thread.model_route() {
                leading(
                    FooterRank::Provider,
                    "footer-provider",
                    None,
                    provider.to_string().into(),
                    Color::Muted,
                );
            }
            for status in [
                thread.omp.scheduling.loop_status(),
                thread.omp.scheduling.schedule_status(now),
            ]
            .into_iter()
            .flatten()
            {
                leading(
                    FooterRank::Schedule,
                    "footer-schedule",
                    None,
                    status.into(),
                    Color::Accent,
                );
            }
        }

        let mut trailing = |rank, selector, icon, text: SharedString| {
            parts.push(FooterPart {
                rank,
                selector,
                icon,
                text,
                color: Color::Muted,
                is_trailing: true,
                tooltip: None,
            })
        };
        trailing(
            FooterRank::Branch,
            "footer-branch",
            Some(IconName::GitBranch),
            self.branch.clone().unwrap_or_else(|| "Local".into()),
        );
        if self.is_linked_worktree {
            trailing(
                FooterRank::Worktree,
                "footer-worktree",
                None,
                "Worktree".into(),
            );
        }
        if matches!(thread.status, ThreadStatus::Working { .. }) {
            if let Some(rate) = thread.live_tokens_per_second() {
                trailing(
                    FooterRank::Rate,
                    "footer-live-rate",
                    None,
                    live_rate_label(rate).into(),
                );
            }
        } else if let Some(rate) = thread.last_turn.as_ref().and_then(turn_rate_label) {
            trailing(FooterRank::Rate, "footer-turn-rate", None, rate.into());
        }
        if let Some(cost) = &thread.cost {
            trailing(
                FooterRank::Cost,
                "footer-cost",
                None,
                if cost.currency.eq_ignore_ascii_case("USD") {
                    format_cost(cost.amount).into()
                } else {
                    format!("{:.2} {}", cost.amount, cost.currency).into()
                },
            );
        }
        if let Some(credits) = thread.credits {
            trailing(
                FooterRank::Credits,
                "footer-credits",
                None,
                format_credits(credits).into(),
            );
        }
        let status_selector = if thread.is_stopping() {
            "footer-stopping"
        } else {
            "footer-status"
        };
        trailing(FooterRank::Status, status_selector, None, status);
        parts
    }

    fn render_footer(&self, window: &Window, cx: &App) -> AnyElement {
        let mut parts = self.footer_parts(cx);
        if let Some(column) = self.column_width(window) {
            let rem_size = window.rem_size();
            let room = column - rems(1.).to_pixels(rem_size);
            let separator = FOOTER_SEPARATOR_GAPS.to_pixels(rem_size)
                + text_width("·".into(), AgentText::Caption, window, cx);
            let mut widths = parts
                .iter()
                .map(|part| {
                    let icon = part
                        .icon
                        .map_or(px(0.), |_| FOOTER_ICON_WIDTH.to_pixels(rem_size));
                    let text = text_width(part.text.clone(), AgentText::Caption, window, cx);
                    let text = if part.rank == FooterRank::Branch {
                        text.min(FOOTER_BRANCH_WIDTH.to_pixels(rem_size))
                    } else {
                        text
                    };
                    icon + separator + text
                })
                .collect::<Vec<_>>();
            if self.thread.read(cx).harness != Harness::Omp {
                let quota = |(index, part): (usize, &FooterPart)| {
                    (part.rank == FooterRank::Quota).then_some(index)
                };
                let quota = parts
                    .iter()
                    .enumerate()
                    .filter_map(quota)
                    .collect::<Vec<_>>();
                let used = quota
                    .iter()
                    .fold(px(0.), |used, index| used + widths[*index]);
                let reserved = separator
                    + text_width(USAGE_PENDING_TEXT.into(), AgentText::Caption, window, cx);
                if let Some(first) = quota.first() {
                    widths[*first] += (reserved - used).max(px(0.));
                }
            }
            let mut order = parts.iter().zip(widths).enumerate().collect::<Vec<_>>();
            order.sort_by_key(|(_, (part, _))| part.rank);
            let mut used = px(0.);
            let dropped = order
                .into_iter()
                .filter_map(|(index, (part, width))| {
                    used += width;
                    (used > room && part.rank > FooterRank::Branch).then_some(index)
                })
                .collect::<HashSet<_>>();
            let mut index = 0;
            parts.retain(|_| {
                let is_kept = !dropped.contains(&index);
                index += 1;
                is_kept
            });
        }
        let (trailing, leading): (Vec<_>, Vec<_>) =
            parts.into_iter().partition(|part| part.is_trailing);
        h_flex()
            .id("session-footer")
            .debug_selector(|| "session-footer".into())
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px_2()
            .gap_3()
            .justify_between()
            .child(dotted_row(leading).flex_none())
            .child(dotted_row(trailing))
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
                self.harness_panel_gate = None;
            }
            if self.harness_panel != open_panel {
                self.harness_panel_scroll.set_offset(Point::default());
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
        Some(
            self.harness_panel_presence.present(
                "harness-panel",
                SurfaceMotion::INLINE_CARD,
                is_revealed,
                v_flex()
                    .debug_selector(|| "harness-panel".into())
                    .min_h_0()
                    .child(panel)
                    .hidden_until(is_revealed),
                cx,
            ),
        )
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
        let cards = self.present_cards(cards, cx);
        let mut shown_panel = None;
        let mut leaving_panel = None;
        if let Some(panel) = self.render_harness_panel(cx) {
            if self.harness_panel_presence.is_shown() {
                shown_panel = Some(panel);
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
        let model_hub = self.render_model_hub();
        self.fit_placeholder(window, cx);
        let composer = self.render_composer(window, cx);
        let footer = self.render_footer(window, cx);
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
                    .when(!cards.is_empty() || shown_panel.is_some(), |this| {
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
                                .when(self.harness_panel_presence.is_shown(), |this| {
                                    this.occlude()
                                })
                                .gap_2()
                                .children(
                                    cards.into_iter().map(|card| {
                                        div().flex_none().w_full().min_w_0().child(card)
                                    }),
                                )
                                .children(shown_panel.map(|panel| {
                                    v_flex().w_full().min_w_0().min_h_0().child(panel)
                                })),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .child(composer)
                            .children(leaving_panel.map(|panel| {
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
                            }))
                            .children(suggestions.map(|suggestions| {
                                deferred(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .bottom(relative(1.))
                                        .w_full()
                                        .pb_2()
                                        .occlude()
                                        .child(suggestions),
                                )
                            }))
                            .children(model_hub),
                    )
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

fn placeholder(harness: Harness) -> &'static str {
    match harness {
        Harness::Omp => "Send follow-up…  / for commands, @ for files, ^ for models",
        Harness::Codex => "Send follow-up…  / for commands, $ for skills, @ for files",
        Harness::ClaudeCode | Harness::KiroCli => "Send follow-up…  / for commands, @ for files",
    }
}

pub(super) fn context_ring_track(cx: &App) -> Hsla {
    cx.theme().colors().border
}

fn text_width(text: SharedString, style: AgentText, window: &Window, cx: &App) -> Pixels {
    let run = TextRun {
        len: text.len(),
        font: style.font(cx),
        ..TextRun::default()
    };
    window
        .text_system()
        .shape_line(text, style.size(cx), &[run], None)
        .width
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

fn dotted_row(parts: Vec<FooterPart>) -> Div {
    let count = parts
        .iter()
        .filter(|part| part.selector != USAGE_PENDING_SELECTOR)
        .count();
    h_flex()
        .min_w_0()
        .gap_1()
        .children(
            parts
                .into_iter()
                .enumerate()
                .flat_map(move |(index, part)| {
                    let separator = (index + 1 < count).then(|| {
                        Label::new("·")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .into_any_element()
                    });
                    let selector = part.selector;
                    let item =
                        h_flex()
                            .debug_selector(move || selector.into())
                            .gap_1()
                            .when(selector == USAGE_PENDING_SELECTOR, |item| item.invisible())
                            .map(|item| {
                                if part.rank == FooterRank::Branch {
                                    item.min_w_0()
                                } else {
                                    item.flex_none()
                                }
                            })
                            .children(part.icon.map(|icon| {
                                Icon::new(icon).size(IconSize::XSmall).color(Color::Muted)
                            }))
                            .child(
                                Label::new(part.text)
                                    .size(LabelSize::Small)
                                    .color(part.color)
                                    .truncate(),
                            );
                    let item = match part.tooltip {
                        Some(tooltip) => item
                            .id(selector)
                            .tooltip(Tooltip::text(tooltip))
                            .into_any_element(),
                        None => item.into_any_element(),
                    };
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
