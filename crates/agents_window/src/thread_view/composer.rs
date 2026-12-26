//! What floats over the end of the transcript: the box to answer the agent in, what the agent
//! waits on above it, and the session's numbers below it. It is a view of its own, so typing
//! draws nothing of the transcript, and the transcript growing nothing of it.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use agent_client_protocol_schema::v1::PlanEntryStatus;
use chrono::Utc;
use editor::{Editor, EditorEvent, HighlightKey, MultiBufferOffset};
use gpui::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, ExternalPaths, FocusHandle,
    Focusable, HighlightStyle, Hsla, Pixels, Point, Rems, ScrollHandle, SharedString, Subscription,
    Task, TextRun, WeakEntity, Window, deferred, px, rems,
};
use picker::Picker;
use theme::ActiveTheme as _;
use ui::{
    ButtonLike, CircularProgress, ContextMenu, ContextMenuEntry, GLASS_RADIUS_MEDIUM,
    GatedSurface as _, LoadingGate, PopoverMenu, PopoverMenuHandle, ReadyGate, SurfaceMotion,
    SurfacePresence, Tooltip, prelude::*,
};
use util::ResultExt as _;
use zed_actions::editor::{MoveDown, MoveUp};

use super::{
    activity_bar::ActivitySection,
    attachments::{
        Incoming, PastedImage, accept_file_drops, attached_files_strip, attached_images_strip,
        hide_image_markers, image_marker, images_still_marked, next_image_number, pick_files,
        without_markers,
    },
    child_session_view::SubagentClocks,
    elicitation_card::{ElicitationCard, request_inset},
    file_cards::OpenMedia,
    format::{
        format_cost, format_credits, format_duration, format_tokens, live_rate_label,
        turn_rate_label,
    },
    model_hub::ModelHub,
    model_picker::{ModelPickerDelegate, model_button_label},
    named,
    omp_panel::{OmpTab, add_omp_menu_entries},
    permission_prompts::{
        PermissionPrompts, command_box, is_in_transcript, question_header, question_title,
    },
    prompt_history::{Recall, RecalledPrompt},
    pulse::Pulses,
    session_controls::{SessionPickerDelegate, history_entry_label},
    suggestions::{Completes, Completion, EarlyKey, SuggestionKind},
    timeline::EntryKey,
    tool_body::ToolSection,
    tool_body::{ToolCache, ToolLook, render_sections},
};
use crate::{
    SendMessage, StopTurn, composer_card, design,
    harness::Harness,
    shell_environment,
    text_style::{AgentText, text_field},
    thread::working_folder::WorkingFolder,
    thread::{
        AgentThread, OptionCategory, PendingPermission, PlanItem, ThreadEvent, ThreadOption,
        ThreadStatus,
        elicitation::ElicitationResponse,
        keywords,
        kiro::{self, KiroTab},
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
const FOOTER_SIDE_PADDING: Pixels = px(9.);
const FOOTER_ITEM_PADDING: Pixels = px(7.);
const FOOTER_ITEM_GAP: Pixels = px(2.);
const FOOTER_ICON_SIDE: Pixels = px(14.);
const FOOTER_ICON_GAP: Pixels = px(5.);
const FOOTER_BRANCH_WIDTH: Pixels = px(90.);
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
    Folder,
    Branch,
    Schedule,
    Quota,
    Worktree,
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
    pub(super) pulses: Pulses,
    placeholder_shortened: bool,
    placeholder_shown: &'static str,
    pub(super) settled_plan: Vec<PlanItem>,
    branch: Option<SharedString>,
    is_linked_worktree: bool,
    /// Set while the agent works outside the session's checkout.
    working: Option<WorkingFolder>,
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
    pub(crate) completion: Completion,
    /// The keyword colours painted in the composer now.
    pub(super) highlighted_stops: Vec<usize>,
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
        let placeholder = SHORT_PLACEHOLDER;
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
                    .completion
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
            pulses: Pulses::default(),
            placeholder_shortened: false,
            placeholder_shown: placeholder,
            settled_plan: Vec::new(),
            branch,
            working: None,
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
            completion: Completion::new(),
            highlighted_stops: Vec::new(),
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

    fn column_width(&self) -> Option<Pixels> {
        let width = self.width.get();
        (width > px(0.)).then(|| {
            (width - design::COLUMN_MARGIN * 2.)
                .max(px(0.))
                .min(design::COLUMN_WIDTH)
        })
    }

    fn fit_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(column) = self.column_width() else {
            return;
        };
        let full = {
            let thread = self.thread.read(cx);
            thread.message_placeholder().unwrap_or(SHORT_PLACEHOLDER)
        };
        let room = column - design::COLUMN_INSET * 2.;
        let is_cut = text_width(
            SharedString::new_static(full),
            AgentText::Message,
            window,
            cx,
        ) > room;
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
        let ComposerDraft { text, images } = draft;
        self.pasted_images = images;
        self.composer.update(cx, |editor, cx| {
            editor.set_text(text, window, cx);
            editor.move_to_end(&editor::actions::MoveToEnd, window, cx);
        });
        hide_image_markers(&self.composer, &self.pasted_images, window, cx);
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
            | ThreadEvent::SubagentRanCommand
            | ThreadEvent::WorkingFolderMoved => {}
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

    pub(crate) fn set_working_folder(
        &mut self,
        working: Option<WorkingFolder>,
        cx: &mut Context<Self>,
    ) {
        self.working = working;
        cx.notify();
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
        self.completion.suggestions = None;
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
        self.completion.suggestions = None;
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
                let (details, shows_call) = self
                    .render_permission_details(index, permission, window, cx)
                    .map_or((None, false), |(details, shows_call)| {
                        (Some(details), shows_call)
                    });
                // The title is often the command, and the output beside it need not repeat it.
                let title = (!shows_call).then(|| {
                    command_box(permission.title.clone(), cx)
                        .debug_selector(move || format!("permission-title-{index}"))
                });
                design::question_card(cx)
                    .debug_selector(move || format!("permission-card-{index}"))
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_3()
                    .child(question_header(question_title(thread, permission), show))
                    .children(title)
                    .children(details)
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
    /// command. The flag says that the command or the change itself is among it.
    fn render_permission_details(
        &self,
        index: usize,
        permission: &PendingPermission,
        window: &Window,
        cx: &App,
    ) -> Option<(AnyElement, bool)> {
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
        let shows_call = sections.iter().any(|section| {
            matches!(
                section,
                ToolSection::Command { .. } | ToolSection::Diff { .. }
            )
        });
        let scroll = self.permission_prompts.read(cx).details_scroll(permission);
        Some((
            request_inset(("permission-details", index), &scroll, cx)
                .debug_selector(move || format!("permission-details-{index}"))
                .children(
                    render_sections(
                        &format!("permission-{}", permission.request_id),
                        &sections,
                        &thread.directory,
                        None,
                        window,
                        cx,
                    )
                    .into_iter()
                    .map(|section| div().flex_none().w_full().min_w_0().child(section)),
                )
                .into_any_element(),
            shows_call,
        ))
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

    fn render_control_options(&self, cx: &App) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let thread = self.thread.read(cx);
        if let Some(model) = thread.stored_model() {
            let full = model_button_label(&model.choices, &model.current).text();
            let shown = without_claude_prefix(full.clone());
            let stored = div()
                .min_w_0()
                .debug_selector(|| "stored-model".into())
                .child(
                    option_trigger("stored-model", shown)
                        .disabled(true)
                        .tooltip(Tooltip::text(full)),
                )
                .into_any_element();
            return (Vec::new(), vec![stored]);
        }
        let is_kiro = thread.harness == Harness::KiroCli;
        let mut options = thread
            .options
            .iter()
            .filter(|option| {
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
        let mut left = Vec::new();
        let mut models = Vec::new();
        let mut efforts = Vec::new();
        for option in options {
            match option.category {
                OptionCategory::Model => models.push(option),
                OptionCategory::Mode | OptionCategory::Other => {
                    left.push(self.render_option_menu(option, false))
                }
                OptionCategory::Thinking => efforts.push(option),
            }
        }
        let has_effort = !efforts.is_empty();
        let mut right = Vec::new();
        for model in models {
            right.push(self.render_model_picker(model, has_effort));
        }
        for effort in efforts {
            let menu = self.render_option_menu(effort, true);
            // The two buttons read as one label, "Opus 5.6 Max".
            right.push(
                div()
                    .min_w_0()
                    .ml(design::EFFORT_PULL)
                    .child(menu)
                    .into_any_element(),
            );
        }
        (left, right)
    }

    /// An option's menu is built when it is opened, from what the option offers then.
    fn render_option_menu(&self, option: &ThreadOption, on_right: bool) -> AnyElement {
        let id = SharedString::from(format!("thread-option-{}", option.id));
        let selector = id.clone();
        let thread = self.thread.downgrade();
        let option_id = option.id.clone();
        #[cfg(test)]
        let menus_built = self.menus_built.clone();
        let color = if option.category == OptionCategory::Thinking {
            Color::Muted
        } else {
            Color::Default
        };
        let anchor = if on_right {
            gpui::Anchor::BottomRight
        } else {
            gpui::Anchor::BottomLeft
        };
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
                        option_trigger_colored("option-menu-trigger", option.current_name(), color),
                        Tooltip::text(option.name.clone()),
                    )
                    .anchor(anchor),
            )
            .into_any_element()
    }

    /// Models go in a searchable list grouped by provider: omp offers
    /// hundreds.
    fn render_model_picker(&self, option: &ThreadOption, with_effort: bool) -> AnyElement {
        let thread = self.thread.downgrade();
        let option_id = option.id.clone();
        let full = model_button_label(&option.choices, &option.current).text();
        let shown = without_claude_prefix(full.clone());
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
                        model_trigger("model-picker-trigger", shown, !with_effort),
                        Tooltip::text(full),
                    )
                    .anchor(gpui::Anchor::BottomRight),
            )
            .into_any_element()
    }

    pub(super) fn open_media(&self, cx: &Context<Self>) -> OpenMedia {
        let composer_area = cx.weak_entity();
        Rc::new(move |path, _, cx| {
            composer_area
                .update(cx, |_, cx| cx.emit(ComposerEvent::OpenFile(path)))
                .ok();
        })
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
        let can_send = self.can_send(cx);
        let (icon, title) = if self.sending_queues(cx) {
            (IconName::QueueMessage, "Queue for After This Turn")
        } else {
            (IconName::ArrowUp, "Send")
        };
        let send_fill = if can_send && has_text {
            cx.theme().colors().text_accent
        } else {
            ui::raised_fill(cx)
        };
        let send_icon_color = if can_send && has_text {
            Color::Custom(gpui::white())
        } else {
            Color::Placeholder
        };
        let stop_fill = if cx.theme().appearance().is_light() {
            gpui::black().opacity(0.10)
        } else {
            gpui::white().opacity(0.14)
        };
        h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .when(!running || has_text, |this| {
                let button =
                    ButtonLike::new("send-message")
                        .style(ButtonStyle::Transparent)
                        .width(design::ROUND_BUTTON_SIDE)
                        .height(design::ROUND_BUTTON_SIDE.into())
                        .disabled(!can_send)
                        .aria_label(SharedString::from(title))
                        .tooltip(Tooltip::for_action_title(title, &SendMessage))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.send_or_accept_suggestion(window, cx)
                        }))
                        .child(
                            Icon::new(icon)
                                .size(IconSize::Medium)
                                .color(send_icon_color),
                        );
                this.child(round_action_button(icon, send_fill, button))
            })
            .when(running, |this| {
                let button = ButtonLike::new("stop-turn")
                    .style(ButtonStyle::Transparent)
                    .width(design::ROUND_BUTTON_SIDE)
                    .height(design::ROUND_BUTTON_SIDE.into())
                    .aria_label("Stop")
                    .tooltip(Tooltip::for_action_title("Stop", &StopTurn))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_turn(cx)))
                    .child(
                        Icon::new(IconName::Stop)
                            .size(IconSize::Medium)
                            .color(Color::Default),
                    );
                this.child(round_action_button(IconName::Stop, stop_fill, button))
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
        let (left_options, right_options) = self.render_control_options(cx);
        let option_count = left_options.len() + right_options.len();
        let plus = self.render_plus_button(cx);
        let actions = self.render_actions(cx);
        let rem_size = window.rem_size();
        let room = self
            .column_width()
            .map(|column| column - (px(1.) + px(8.)) * 2.);
        let options_width = MIN_OPTION_WIDTH.to_pixels(rem_size) * option_count as f32;
        let controls_width =
            COMPOSER_CONTROL_WIDTH.to_pixels(rem_size) * (1 + TRAILING_CONTROLS) as f32;
        let stacks_options =
            option_count > 0 && room.is_some_and(|room| controls_width + options_width > room);
        let wraps_options = room.is_some_and(|room| options_width > room);
        let left_options = h_flex()
            .min_w_0()
            .items_center()
            .gap(px(2.))
            .children(left_options);
        let right_options = h_flex()
            .min_w_0()
            .items_center()
            .gap(px(2.))
            .children(right_options);
        let context_usage = self.render_context_usage(cx);
        let toolbar = if stacks_options {
            v_flex()
                .min_w_0()
                .gap_1()
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(2.))
                        .when(wraps_options, |row| row.flex_wrap())
                        .child(left_options)
                        .child(div().flex_1())
                        .child(right_options),
                )
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(2.))
                        .child(plus)
                        .child(div().flex_1())
                        .children(context_usage)
                        .child(actions),
                )
        } else {
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(2.))
                .child(plus)
                .child(left_options)
                .child(div().flex_1())
                .child(right_options)
                .children(context_usage)
                .child(actions)
        };
        let queued = self.render_queue(cx);
        let strip = self.render_strip(cx);
        let edits = self.render_edit_files(cx);
        let card = composer_card(cx)
            .debug_selector(|| "thread-composer".into())
            .key_context("AgentComposer")
            .on_action(cx.listener(Self::send_message))
            .on_action(cx.listener(Self::cycle_mode))
            .overflow_hidden()
            .children(queued)
            .children(strip)
            .children(edits)
            .children(
                attached_images_strip(&self.pasted_images, &self.composer, cx)
                    .map(|strip| strip.pt(px(12.)).px(px(12.))),
            )
            .children(
                attached_files_strip(
                    &self.composer,
                    &self.thread.read(cx).directory,
                    self.open_media(cx),
                    cx,
                )
                .map(|strip| strip.pt(px(12.)).px(px(12.))),
            )
            .child(
                div()
                    .pt(px(12.))
                    .px(px(15.))
                    .pb(px(6.))
                    // On the field alone: the card also holds the box of a waiting message.
                    // Before the editor moves its cursor: the keys walk an open list.
                    .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                        if this.move_suggestion(-1, cx)
                            || this.recall_prompt(Recall::Earlier, window, cx)
                        {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        if this.move_suggestion(1, cx)
                            || this.recall_prompt(Recall::Later, window, cx)
                        {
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
                    .child(text_field(&self.composer, AgentText::Message, cx)),
            )
            .child(div().pt(px(2.)).px(px(8.)).pb(px(8.)).child(toolbar));
        accept_file_drops(
            card,
            cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.attach(Incoming::Files(paths.paths().to_vec()), window, cx)
            }),
        )
        .into_any_element()
    }

    fn render_plus_button(&self, cx: &Context<Self>) -> AnyElement {
        let weak_thread = self.thread.downgrade();
        let weak_view = cx.entity().downgrade();
        let history_menu = self.history_menu.clone();
        let menu = PopoverMenu::new("composer-menu")
            .menu(move |window, cx| {
                let weak_thread = weak_thread.clone();
                let weak_view = weak_view.clone();
                let history_menu = history_menu.clone();
                Some(ContextMenu::build(
                    window,
                    cx,
                    move |mut menu, _window, cx| {
                        menu = menu.fixed_width(px(250.).into());
                        let attach_view = weak_view.clone();
                        menu = menu.item(
                            ContextMenuEntry::new("Attach files…")
                                .icon(IconName::Image)
                                .handler(move |window, cx| {
                                    attach_view
                                        .update(cx, |_, cx| {
                                            pick_files(
                                                window,
                                                cx,
                                                |this: &mut ComposerArea, paths, window, cx| {
                                                    this.attach(Incoming::Files(paths), window, cx);
                                                },
                                            );
                                        })
                                        .log_err();
                                }),
                        );
                        let history = weak_thread
                            .read_with(cx, |thread, _| history_entry_label(thread))
                            .ok()
                            .flatten();
                        if let Some(label) = history {
                            let running = weak_thread
                                .read_with(cx, |thread, _| thread.status.is_running())
                                .unwrap_or(true);
                            let show = history_menu.clone();
                            let can_resume = weak_thread
                                .read_with(cx, |thread, _| thread.can_resume())
                                .unwrap_or(false);
                            let icon = if can_resume {
                                IconName::Clock
                            } else {
                                IconName::Plus
                            };
                            let entry = ContextMenuEntry::new(label).icon(icon);
                            menu = menu.item(entry.disabled(running).handler(move |window, cx| {
                                let show = show.clone();
                                // Opened after this menu has given the focus back, so
                                // that closing the list returns it there again.
                                window.defer(cx, move |window, cx| {
                                    window.defer(cx, move |window, cx| show.show(window, cx));
                                });
                            }));
                        }
                        let running = weak_thread
                            .read_with(cx, |thread, _| thread.status.is_running())
                            .unwrap_or(true);
                        let is_kiro = weak_thread
                            .read_with(cx, |thread, _| thread.kiro().is_some())
                            .unwrap_or(false);
                        if is_kiro {
                            menu = menu.separator();
                            menu = super::kiro_panel::add_kiro_menu_entries(menu, &weak_view);
                        } else if !running {
                            let is_omp = weak_thread
                                .read_with(cx, |thread, _| thread.harness == Harness::Omp)
                                .unwrap_or(false);
                            if is_omp {
                                menu = menu.separator();
                                menu = add_omp_menu_entries(menu, &weak_thread, &weak_view);
                            }
                        }
                        menu
                    },
                ))
            })
            .trigger_with_tooltip(
                IconButton::new("composer-menu", IconName::Plus)
                    .icon_size(IconSize::Medium)
                    .icon_color(Color::Muted)
                    .box_size(design::ROUND_BUTTON_SIDE)
                    .corner_radius(GLASS_RADIUS_MEDIUM)
                    .aria_label("Add files and more"),
                Tooltip::text("Add files and more"),
            )
            .anchor(gpui::Anchor::BottomLeft);
        let wrapper = h_flex()
            .relative()
            .flex_none()
            .debug_selector(|| "composer-menu".into())
            .child(menu);
        wrapper
            .when_some(self.render_history_menu(cx), |this, history| {
                this.child(history)
            })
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

    pub(super) fn status_text(&self, cx: &App) -> SharedString {
        let thread = self.thread.read(cx);
        match &thread.status {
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
        }
    }

    pub(super) fn status_color(&self, cx: &App) -> Color {
        let thread = self.thread.read(cx);
        match &thread.status {
            ThreadStatus::Failed(_) => Color::Error,
            ThreadStatus::Idle if thread.last_turn_failed() => Color::Error,
            ThreadStatus::NeedsApproval => Color::Warning,
            _ => Color::Muted,
        }
    }

    #[cfg(test)]
    pub(crate) fn footer_status(&self, cx: &App) -> Option<SharedString> {
        Some(self.status_text(cx))
    }

    pub(crate) fn usage_details(&self, cx: &App) -> Vec<(SharedString, SharedString)> {
        let thread = self.thread.read(cx);
        let now = Utc::now();
        let quota = self.quota(cx);
        let mut rows = Vec::new();
        if let Some(quota) = &quota {
            if let Some(plan) = &quota.plan {
                rows.push((plan.clone(), SharedString::from("")));
            }
            for window in &quota.windows {
                let label: SharedString = usage::quota_label(window).into();
                let percent = usage::quota_percent(window);
                let value: SharedString = match usage::quota_reset(window, now) {
                    Some(reset) => format!("{percent} · resets in {reset}").into(),
                    None => percent.into(),
                };
                rows.push((label, value));
            }
        }
        if thread.harness == Harness::Omp
            && let Some((provider, _)) = thread.model_route()
        {
            rows.push(("Provider".into(), provider.to_string().into()));
        }
        if let Some((percent, _)) = self.context_usage(cx) {
            rows.push(("Context".into(), format!("{percent:.0}%").into()));
        }
        let speed = if matches!(thread.status, ThreadStatus::Working { .. }) {
            thread.live_tokens_per_second().map(live_rate_label)
        } else {
            thread.last_turn.as_ref().and_then(turn_rate_label)
        };
        if let Some(speed) = speed {
            rows.push(("Speed".into(), speed.into()));
        }
        if let Some(cost) = &thread.cost {
            let text = if cost.currency.eq_ignore_ascii_case("USD") {
                format_cost(cost.amount)
            } else {
                format!("{:.2} {}", cost.amount, cost.currency)
            };
            rows.push(("Cost".into(), text.into()));
        }
        if let Some(credits) = quota.as_ref().and_then(|quota| quota.credits.clone()) {
            rows.push(("Credits".into(), credits));
        }
        if let Some(credits) = thread.credits {
            let label = if quota.as_ref().is_some_and(|quota| quota.credits.is_some()) {
                "Credits spent"
            } else {
                "Credits"
            };
            rows.push((label.into(), format_credits(credits).into()));
        }
        rows
    }

    /// The words of the line under the message field, for tests.
    #[cfg(test)]
    pub(crate) fn footer_texts(&self, cx: &App) -> Vec<SharedString> {
        self.footer_parts(cx)
            .into_iter()
            .map(|part| part.text)
            .collect()
    }

    fn footer_parts(&self, cx: &App) -> Vec<FooterPart> {
        let thread = self.thread.read(cx);
        let now = Utc::now();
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
        let mut parts = Vec::new();
        let mut push = |rank,
                        selector,
                        icon,
                        text: SharedString,
                        color,
                        is_trailing,
                        tooltip: Option<SharedString>| {
            parts.push(FooterPart {
                rank,
                selector,
                icon,
                text,
                color,
                is_trailing,
                tooltip,
            })
        };
        let shown_folder = self
            .working
            .as_ref()
            .map_or(&thread.directory, |working| &working.folder);
        let folder: SharedString = shown_folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| shown_folder.to_string_lossy().into_owned())
            .into();
        let branch = match &self.working {
            Some(working) => working.branch.clone(),
            None => self.branch.clone(),
        };
        push(
            FooterRank::Folder,
            "footer-folder",
            Some(IconName::Folder),
            folder,
            Color::Placeholder,
            false,
            self.working
                .as_ref()
                .map(|working| working.folder.to_string_lossy().into_owned().into()),
        );
        push(
            FooterRank::Branch,
            "footer-branch",
            Some(IconName::GitBranch),
            branch.unwrap_or_else(|| "Local".into()),
            Color::Placeholder,
            false,
            None,
        );
        let is_linked_worktree = self
            .working
            .as_ref()
            .map_or(self.is_linked_worktree, |working| {
                working.is_linked_worktree
            });
        if is_linked_worktree {
            push(
                FooterRank::Worktree,
                "footer-worktree",
                None,
                "Worktree".into(),
                Color::Placeholder,
                false,
                None,
            );
        }
        if thread.harness == Harness::Omp {
            for status in [
                thread.omp.scheduling.loop_status(),
                thread.omp.scheduling.schedule_status(now),
            ]
            .into_iter()
            .flatten()
            {
                push(
                    FooterRank::Schedule,
                    "footer-schedule",
                    None,
                    status.into(),
                    Color::Accent,
                    true,
                    None,
                );
            }
        }
        if let Some(quota) = self.quota(cx) {
            for window in &quota.windows {
                let color = match quota_color(window.used_percent) {
                    Color::Muted => Color::Placeholder,
                    color => color,
                };
                push(
                    FooterRank::Quota,
                    "footer-quota",
                    None,
                    format!(
                        "{} {}",
                        usage::quota_label(window),
                        usage::quota_percent(window)
                    )
                    .into(),
                    color,
                    true,
                    None,
                );
            }
            if agent_quota.is_some() && quota.windows.is_empty() && quota.credits.is_none() {
                push(
                    FooterRank::Quota,
                    "footer-no-usage",
                    None,
                    "No usage data".into(),
                    Color::Placeholder,
                    true,
                    None,
                );
            }
            if quota.windows.is_empty()
                && let Some(credits) = quota.credits
            {
                push(
                    FooterRank::Quota,
                    "footer-quota-credits",
                    None,
                    credits,
                    Color::Placeholder,
                    true,
                    None,
                );
            }
            if let Some(stale_text) = stale_text {
                push(
                    FooterRank::Quota,
                    "footer-usage-stale",
                    None,
                    stale_text,
                    Color::Placeholder,
                    true,
                    stale_tooltip,
                );
            }
        } else if usage_problem.is_some() {
            push(
                FooterRank::Quota,
                USAGE_PROBLEM_SELECTOR,
                None,
                "Usage unavailable".into(),
                Color::Placeholder,
                true,
                usage_problem,
            );
        } else if thread.harness != Harness::Omp {
            push(
                FooterRank::Quota,
                USAGE_PENDING_SELECTOR,
                None,
                USAGE_PENDING_TEXT.into(),
                Color::Placeholder,
                true,
                None,
            );
        }
        parts
    }

    fn render_footer(&self, window: &Window, cx: &App) -> AnyElement {
        let mut parts = self.footer_parts(cx);
        if let Some(column) = self.column_width() {
            let separator =
                FOOTER_ITEM_GAP * 2. + text_width("·".into(), AgentText::Caption, window, cx);
            let mut widths = parts
                .iter()
                .map(|part| {
                    let padding = FOOTER_ITEM_PADDING * 2.;
                    let icon = part
                        .icon
                        .map_or(px(0.), |_| FOOTER_ICON_SIDE + FOOTER_ICON_GAP);
                    let text = text_width(part.text.clone(), AgentText::Caption, window, cx);
                    let text = if part.rank == FooterRank::Branch {
                        text.min(FOOTER_BRANCH_WIDTH)
                    } else {
                        text
                    };
                    let separator = if part.is_trailing { separator } else { px(0.) };
                    padding + icon + text + separator
                })
                .collect::<Vec<_>>();
            if self.thread.read(cx).harness != Harness::Omp {
                let quota = parts
                    .iter()
                    .enumerate()
                    .filter_map(|(index, part)| (part.rank == FooterRank::Quota).then_some(index))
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
            let room = column - FOOTER_SIDE_PADDING * 2.;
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
        let (mut right, left): (Vec<_>, Vec<_>) =
            parts.into_iter().partition(|part| part.is_trailing);
        let details = self.usage_details(cx);
        // The details need something to point at, also without limits or room for them.
        if right.is_empty() && !details.is_empty() {
            right.push(FooterPart {
                rank: FooterRank::Quota,
                selector: "footer-usage-details",
                icon: None,
                text: "Usage".into(),
                color: Color::Placeholder,
                is_trailing: true,
                tooltip: None,
            });
        }
        let tooltip_rows = details.clone();
        let right = h_flex()
            .id("session-footer-right")
            .min_w_0()
            .items_center()
            .when(!details.is_empty(), |this| {
                this.tooltip(move |_, cx| {
                    let rows = tooltip_rows.clone();
                    cx.new(|_| UsageCard { rows }).into()
                })
            })
            .child(footer_parts_row(right, true));
        h_flex()
            .id("session-footer")
            .debug_selector(|| "session-footer".into())
            .w_full()
            .min_w_0()
            .h(px(30.))
            .px(FOOTER_SIDE_PADDING)
            .gap(FOOTER_ITEM_GAP)
            .items_center()
            .overflow_hidden()
            .justify_between()
            .child(footer_parts_row(left, false).flex_none())
            .child(right)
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
        self.pulses.clear();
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
            .completion
            .suggestions
            .as_ref()
            .is_some_and(|suggestions| suggestions.searching);
        self.completion
            .suggestions_loading
            .set_loading(is_searching, cx);
        let suggestions = self.render_suggestions(cx);
        let model_hub = self.render_model_hub(cx);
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
                v_flex().w_full().min_h_0().px(design::COLUMN_MARGIN).child(
                    design::column()
                        .v_flex()
                        .relative()
                        .min_h_0()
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
                                    .children(cards.into_iter().map(|card| {
                                        div().flex_none().w_full().min_w_0().child(card)
                                    }))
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
                ),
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
    option_trigger_colored(id, label, Color::Default)
}

pub(crate) fn option_trigger_colored(
    id: &'static str,
    label: SharedString,
    color: Color,
) -> Button {
    Button::new(id, label)
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Compact)
        .truncate(true)
        .color(color)
        .end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
}

fn model_trigger(id: &'static str, label: SharedString, with_chevron: bool) -> Button {
    let button = Button::new(id, label)
        .style(ButtonStyle::Transparent)
        .size(ButtonSize::Compact)
        .truncate(true)
        .color(Color::Default);
    if with_chevron {
        button.end_icon(
            Icon::new(IconName::ChevronDown)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
    } else {
        button
    }
}

fn without_claude_prefix(label: SharedString) -> SharedString {
    match label.strip_prefix("Claude ") {
        Some(rest) => rest.to_string().into(),
        None => label,
    }
}

fn round_action_button(icon: IconName, fill: Hsla, button: ButtonLike) -> AnyElement {
    named(
        format!("ICON-{icon:?}"),
        div()
            .size(design::ROUND_BUTTON_SIDE)
            .rounded_full()
            .flex_none()
            .bg(fill)
            .child(button),
    )
    .into_any_element()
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
    let option_id = option.id.clone();
    Some(choices_menu(
        option,
        move |value, cx| {
            thread
                .update(cx, |thread, cx| thread.set_option(&option_id, value, cx))
                .ok();
        },
        window,
        cx,
    ))
}

/// The list of an option's choices, with the current one marked.
pub(crate) fn choices_menu(
    option: ThreadOption,
    on_pick: impl Fn(SharedString, &mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    ContextMenu::build(window, cx, move |mut menu, _, _| {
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
            let on_pick = on_pick.clone();
            let is_current = choice.value == option.current;
            menu = menu.toggleable_entry(
                choice.name,
                is_current,
                ui::IconPosition::Start,
                None,
                move |_, cx| on_pick(choice.value.clone(), cx),
            );
        }
        menu
    })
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

fn footer_parts_row(parts: Vec<FooterPart>, with_separators: bool) -> Div {
    let visible_count = parts
        .iter()
        .filter(|part| part.selector != USAGE_PENDING_SELECTOR)
        .count();
    let mut elements = Vec::new();
    let mut shown = 0;
    for part in parts {
        let is_pending = part.selector == USAGE_PENDING_SELECTOR;
        let selector = part.selector;
        let item = h_flex()
            .debug_selector(move || selector.into())
            .px(FOOTER_ITEM_PADDING)
            .items_center()
            .gap(FOOTER_ICON_GAP)
            .when(part.rank == FooterRank::Branch, |item| item.min_w_0())
            .when(is_pending, |item| item.invisible())
            .when(!is_pending, |item| item.flex_none())
            .children(
                part.icon
                    .map(|icon| Icon::new(icon).size(IconSize::Small).color(part.color)),
            )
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
        elements.push(item);
        if !is_pending {
            shown += 1;
            if with_separators && shown < visible_count {
                elements.push(
                    Label::new("·")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .into_any_element(),
                );
            }
        }
    }
    h_flex()
        .min_w_0()
        .items_center()
        .gap(FOOTER_ITEM_GAP)
        .children(elements)
}

/// The card has room to spell out the short names of the line under the message field.
fn limit_name(label: &SharedString) -> SharedString {
    match label.as_ref() {
        "5h" => "5 hours".into(),
        "7d" => "7 days".into(),
        _ => label.clone(),
    }
}

/// The card of the limits. A plain tooltip stops at the width of a sentence, which cuts it off.
struct UsageCard {
    rows: Vec<(SharedString, SharedString)>,
}

impl Render for UsageCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::tooltip_container(cx, |container, _| {
            container.child(usage_details_table(&self.rows))
        })
    }
}

fn usage_details_table(rows: &[(SharedString, SharedString)]) -> AnyElement {
    v_flex()
        .w(px(306.))
        .gap(px(2.))
        .children(rows.iter().map(|(label, value)| {
            if value.is_empty() {
                Label::new(label.clone())
                    .color(Color::Default)
                    .into_any_element()
            } else {
                // A limit reads "3% · resets in 2h": the reset stands alone at the right.
                let (amount, reset) = match value.split_once(" · ") {
                    Some((amount, reset)) => (SharedString::from(amount.to_string()), Some(reset)),
                    None => (value.clone(), None),
                };
                h_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(92.))
                            .flex_none()
                            .child(Label::new(limit_name(label)).color(Color::Muted)),
                    )
                    .child(div().flex_1().min_w_0().child(Label::new(amount)))
                    .children(
                        reset.map(|reset| Label::new(reset.to_string()).color(Color::Placeholder)),
                    )
                    .into_any_element()
            }
        }))
        .into_any_element()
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
