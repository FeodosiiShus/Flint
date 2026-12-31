//! The transcript of a session: one row per entry, of which only those on screen are drawn. It is
//! a view of its own, drawn again only when the transcript or how it is shown changed.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2433 lines")
)]

mod activity;
mod agent_text;
pub(super) use activity::activity_line;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, hash_map::Entry},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::{
    Anchor, AnyElement, App, Bounds, ClipboardItem, Context, ElementId, Entity, EntityId,
    EventEmitter, FocusHandle, FollowMode, HighlightStyle, Hsla, ListAlignment, ListOffset,
    ListState, MouseButton, Pixels, Point, SharedString, StyledText, Subscription, Task,
    WeakEntity, Window, anchored, deferred, list, point, px, relative,
};
use markdown::{Markdown, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{
    GLASS_RADIUS_LARGE, GLASS_RADIUS_XSMALL, ScrollableHandle, WithScrollbar as _, prelude::*,
    right_click_menu,
};
use util::paths::PathWithPosition;

use super::{
    TextMetrics,
    attachments::{sent_images, shown_text},
    child_session_view::{OpenedSubagent, SubagentClocks},
    code_blocks::{copy_button, copyable},
    composer::keyword_paint::{self, KeywordShimmer},
    file_cards,
    format::format_duration,
    links::{LinkMenu, NamedFiles},
    named,
    permission_prompts::{PermissionPrompts, is_in_transcript},
    pictures::render_pictures,
    pulse::Pulses,
    steps,
    tool_body::{ToolCache, ToolLook, ToolSection},
    turn::prompt_before,
};
use crate::{
    RetrySession, design,
    harness::Harness,
    shell_environment,
    text_style::{AgentText, StyledAgentText as _, markdown_style},
    thread::{
        AgentFile, AgentThread, NoticeKind, SubagentStatus, ThreadEntry, ThreadEvent, ThreadStatus,
        ToolEntry,
        keywords::{self, KeywordLetter},
    },
};

mod attached;
mod chevron;
mod failure;
use failure::{FailureKind, render_failure};
mod prompt_rail;
use prompt_rail::{PromptMark, active_prompt, fit_count, prompt_marks, shown_marks};
mod notices;
mod report;
mod reveal;
mod searchable;
mod sizes;
mod status_icon;
mod step_line;
mod subagent_progress;
mod thoughts;
pub(super) use status_icon::state_icon;
pub(super) use subagent_progress::render_progress;

use notices::{render_empty, render_notice_row};

/// How far past the screen the timeline lays out rows, so scrolling a little
/// shows rows that are ready.
pub(super) const TIMELINE_OVERDRAW: f32 = 1000.;
/// How high the scrollbar takes a row to be that was not laid out yet.
const ESTIMATED_ROW_HEIGHT: Pixels = px(60.);
const STARTING_SHOW_DELAY: Duration = Duration::from_millis(300);
/// Room for the scrollbar's track, over the margin beside the rows.
pub(super) const SCROLLBAR_WIDTH: Pixels = px(14.);
const SHORTEST_SHOWN_THOUGHT: Duration = Duration::from_secs(1);
/// How much of the visible height a page key scrolls by.
const SCROLLED_PAGE_FRACTION: f32 = 0.9;
/// How many lines of a long message are shown while it is folded.
const FOLDED_MESSAGE_ROWS: f32 = 8.;
/// How many lines of text, about 100 characters a line, make a message long.
const MESSAGE_FOLD_AFTER_LINES: usize = 16;
const MESSAGE_LINE_CHARS: usize = 100;

/// What can be opened in the transcript, named so that it stays open when the entries around it
/// change.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum EntryKey {
    Tool(SharedString),
    Thought {
        started: Instant,
        /// Thoughts of a replayed session can start at the same instant.
        ordinal: usize,
    },
    /// A subagent reported by one of the session's tool calls.
    Subagent {
        tool: SharedString,
        subagent: SharedString,
    },
    /// A subagent that runs as a session of its own.
    ChildSession(SharedString),
    User {
        text: SharedString,
        /// The same text can be sent more than once.
        ordinal: usize,
    },
    Notice {
        text: SharedString,
        ordinal: usize,
    },
    Steps(Box<EntryKey>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum CardPart {
    Plan,
    Task,
    Reply,
    Message(usize),
    Thought(usize),
}

/// The command and output of an open tool call, as Markdown, so that ⌘F finds their text
/// where it is on the screen, as it does for a report.
#[derive(Clone)]
pub(super) struct ToolTexts {
    pub(super) command: Option<Entity<Markdown>>,
    pub(super) output: Option<Entity<Markdown>>,
}

/// The tool calls whose command or output ⌘F searches because their body is drawn.
#[derive(Default)]
pub(super) struct ToolTextsById(HashMap<SharedString, ToolTexts>);

impl ToolTextsById {
    pub(super) fn get(&self, tool: &SharedString) -> Option<&ToolTexts> {
        self.0.get(tool)
    }

    pub(super) fn entry(
        &mut self,
        tool: SharedString,
    ) -> std::collections::hash_map::Entry<'_, SharedString, ToolTexts> {
        self.0.entry(tool)
    }

    /// Forgets the texts of a call whose body is no longer drawn as searchable.
    pub(super) fn clear_for(&mut self, tool: &SharedString) {
        self.0.remove(tool);
    }

    pub(super) fn retain(&mut self, is_present: impl Fn(&SharedString) -> bool) {
        self.0.retain(|tool, _| is_present(tool));
    }
}

type CardKey = (EntryKey, CardPart);

/// Markdown a row shows, which has to be measured again once its text was parsed.
struct ParsedText {
    row: usize,
    _subscription: Subscription,
}

pub(super) struct UserMessageText {
    pub(super) markdown: Entity<Markdown>,
    is_long: bool,
    is_open: bool,
}

fn message_is_long(text: &str) -> bool {
    text.lines().count() > MESSAGE_FOLD_AFTER_LINES
        || text.chars().count() > MESSAGE_FOLD_AFTER_LINES * MESSAGE_LINE_CHARS
}

pub(crate) enum TimelineEvent {
    OpenedSubagent(Option<EntryKey>),
    TextsChanged,
    /// A picture or a video to show beside the conversation.
    OpenFile(std::path::PathBuf),
    /// The rail was left with `Esc`: the keyboard goes back to the message field.
    RailEscaped,
}

impl EventEmitter<TimelineEvent> for Timeline {}

pub(crate) struct Timeline {
    pub(super) thread: Entity<AgentThread>,
    /// One row per thread entry, then a row for how the session started or ended and what it
    /// changed.
    pub(crate) list: ListState,
    /// The key of each entry that can be opened, for as many entries as the thread told of.
    keys: Vec<Option<EntryKey>>,
    runs: Vec<steps::Run>,
    waited_tools: HashSet<SharedString>,
    pub(super) messages: Vec<Option<UserMessageText>>,
    report_texts: Vec<Option<Entity<Markdown>>>,
    /// The files of each answer.
    text_files: RefCell<HashMap<EntityId, file_cards::AnswerFiles>>,
    /// The file card under the right click that is being handled, and whether its file is gone.
    pub(super) pressed_file: Option<(AgentFile, bool)>,
    /// What the rows show of a stored conversation until all of it is there.
    stored_tail: Option<Rc<[ThreadEntry]>>,
    /// How many thoughts started at each instant.
    thoughts_started: HashMap<Instant, usize>,
    /// How often each message was sent.
    messages_sent: HashMap<SharedString, usize>,
    notices_sent: HashMap<SharedString, usize>,
    /// Whether the user left an entry open or closed, for those that were clicked. The others are
    /// open only while they matter.
    disclosed: HashMap<EntryKey, bool>,
    /// The finished thoughts that are or were open, as Markdown.
    pub(super) thoughts: HashMap<EntryKey, Entity<Markdown>>,
    pub(super) card_texts: HashMap<CardKey, Entity<Markdown>>,
    /// The commands and outputs of the tool calls that are or were open, as Markdown.
    pub(super) tool_texts: ToolTextsById,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    pub(super) tools: ToolCache,
    pub(super) pulses: Pulses,
    keyword_shimmer: KeywordShimmer,
    pub(super) opened: Option<OpenedSubagent>,
    pub(super) link_menu: Option<LinkMenu>,
    this: WeakEntity<Self>,
    pub(super) subagent_focus: FocusHandle,
    pub(super) clocks: SubagentClocks,
    /// The height at the end of the timeline that other views float over; its last row scrolls
    /// clear of it.
    pub(super) bottom_inset: Rc<Cell<Pixels>>,
    /// The style of the answers, worked out once per drawing of the timeline.
    markdown_style: MarkdownStyle,
    thought_style: MarkdownStyle,
    task_style: MarkdownStyle,
    text_metrics: Option<TextMetrics>,
    parsed_texts: HashMap<EntityId, ParsedText>,
    /// The answer that is still being written.
    streamed_answer: Option<Entity<Markdown>>,
    named_files: Entity<NamedFiles>,
    /// The status and the retry the last row shows.
    shown_status: ThreadStatus,
    shown_retry: Option<SharedString>,
    starting_since: Option<Instant>,
    _starting_timer: Task<()>,
    /// The rail's marks, where the keyboard is, and its preview.
    rail_marks: Vec<PromptMark>,
    /// Which of the marks stand on the rail, by their index among the user's messages.
    rail_shown: Vec<usize>,
    /// The mark in sight.
    rail_active: Option<usize>,
    /// The mark under the pointer.
    rail_hovered: Option<usize>,
    /// Where the marks stand, by their index among the user's messages. The preview
    /// beside the rail covers the mark it previews, so hover-off from it alone is not
    /// the pointer leaving: the pointer is still over the mark's own bounds.
    rail_mark_bounds: HashMap<usize, Bounds<Pixels>>,
    /// Whether the pointer has rested long enough for its preview to show.
    rail_preview_due: bool,
    /// Bumped whenever the hovered mark changes, so a stale timer cannot show a preview.
    rail_hover_generation: u64,
    /// The mark the keyboard is on, once the rail has the keyboard.
    rail_focused: Option<usize>,
    /// Where the keyboard came from, so `Esc` can give it back.
    rail_return_focus: Option<FocusHandle>,
    pub(super) rail_focus: FocusHandle,
    _rail_preview_timer: Task<()>,
    thread_view_composer_focus: Option<FocusHandle>,
    #[cfg(test)]
    pub(crate) renders: usize,
    #[cfg(test)]
    pub(crate) rows_synced: usize,
    _subscriptions: Vec<Subscription>,
}

impl Timeline {
    pub(super) fn new(
        thread: Entity<AgentThread>,
        bottom_inset: Rc<Cell<Pixels>>,
        pulses: Pulses,
        permission_prompts: Entity<PermissionPrompts>,
        clocks: SubagentClocks,
        composer_focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Entries nobody was told of yet are counted here, and must not be heard of again.
        thread.update(cx, |thread, cx| thread.publish(cx));
        let list = ListState::new(0, ListAlignment::Top, px(TIMELINE_OVERDRAW)).measure_all();
        let named_files = cx.new(|_| NamedFiles::default());
        let existing_waited_tools = waited_tools(thread.read(cx));
        let subscriptions = vec![
            cx.subscribe(&thread, |this, _, event, cx| {
                this.follow_thread(event, cx);
                this.read_picture_sizes(event, cx);
            }),
            cx.observe(&thread, |this, thread, cx| {
                this.sync_streamed_answer(cx);
                let (waited, changed, status, retry) = {
                    let thread = thread.read(cx);
                    let waited = waited_tools(thread);
                    let changed = changed_tool_rows(thread, &this.waited_tools, &waited);
                    (waited, changed, thread.status.clone(), thread.retry_line())
                };
                let is_starting = matches!(&status, ThreadStatus::Starting);
                if is_starting && this.starting_since.is_none() {
                    this.starting_since = Some(cx.background_executor().now());
                    this.arm_starting_timer(cx);
                } else if !is_starting && this.starting_since.is_some() {
                    this.starting_since = None;
                    this._starting_timer = Task::ready(());
                }
                if waited != this.waited_tools {
                    this.waited_tools = waited;
                    if let Some(first) = changed.first().copied() {
                        this.rebuild_runs_from_row(first, cx);
                        for row in changed {
                            this.sync_row(row, cx);
                        }
                    }
                    cx.notify();
                }
                if this.shown_status != status || this.shown_retry != retry {
                    this.shown_status = status;
                    this.shown_retry = retry;
                    let last_row = this.keys.len();
                    this.list.remeasure_items(last_row..last_row + 1);
                    cx.notify();
                }
            }),
            cx.observe(&permission_prompts, |_, _, cx| cx.notify()),
            cx.observe(&named_files, |_, _, cx| cx.notify()),
        ];
        let shown_status = thread.read(cx).status.clone();
        let starting_since =
            matches!(shown_status, ThreadStatus::Starting).then(|| cx.background_executor().now());
        let stored_tail = thread.read(cx).stored_tail().cloned();
        let mut this = Self {
            thread,
            list,
            keys: Vec::new(),
            runs: Vec::new(),
            waited_tools: existing_waited_tools,
            messages: Vec::new(),
            report_texts: Vec::new(),
            text_files: RefCell::default(),
            pressed_file: None,
            stored_tail,
            thoughts_started: HashMap::default(),
            messages_sent: HashMap::default(),
            notices_sent: HashMap::default(),
            disclosed: HashMap::default(),
            thoughts: HashMap::default(),
            card_texts: HashMap::default(),
            tool_texts: ToolTextsById::default(),
            permission_prompts,
            tools: ToolCache::default(),
            pulses,
            keyword_shimmer: KeywordShimmer::default(),
            opened: None,
            link_menu: None,
            this: cx.weak_entity(),
            subagent_focus: cx.focus_handle(),
            clocks,
            bottom_inset,
            markdown_style: MarkdownStyle::default(),
            thought_style: MarkdownStyle::default(),
            task_style: MarkdownStyle::default(),
            text_metrics: None,
            parsed_texts: HashMap::default(),
            streamed_answer: None,
            named_files,
            shown_status,
            shown_retry: None,
            starting_since,
            _starting_timer: Task::ready(()),
            rail_marks: Vec::new(),
            rail_shown: Vec::new(),
            rail_active: None,
            rail_hovered: None,
            rail_mark_bounds: HashMap::default(),
            rail_preview_due: false,
            rail_hover_generation: 0,
            rail_focused: None,
            rail_return_focus: None,
            rail_focus: cx.focus_handle(),
            _rail_preview_timer: Task::ready(()),
            thread_view_composer_focus: composer_focus,
            #[cfg(test)]
            renders: 0,
            #[cfg(test)]
            rows_synced: 0,
            _subscriptions: subscriptions,
        };
        this.reset_rows(cx);
        this.sync_streamed_answer(cx);
        this.list.set_follow_mode(FollowMode::Tail);
        if this.starting_since.is_some() {
            this.arm_starting_timer(cx);
        }
        this
    }

    fn arm_starting_timer(&mut self, cx: &mut Context<Self>) {
        self._starting_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STARTING_SHOW_DELAY).await;
            this.update(cx, |this, cx| {
                if this.starting_since.is_some() {
                    cx.notify();
                }
            })
            .ok();
        });
    }

    fn starting_visible(&self, cx: &App) -> bool {
        self.starting_since.is_some_and(|since| {
            cx.background_executor()
                .now()
                .saturating_duration_since(since)
                >= STARTING_SHOW_DELAY
        })
    }

    fn run_at(&self, row: usize) -> Option<&steps::Run> {
        let index = self.runs.partition_point(|run| run.rows.end <= row);
        self.runs.get(index).filter(|run| run.rows.start <= row)
    }

    pub(super) fn row_key(&self, row: usize) -> Option<EntryKey> {
        self.keys.get(row)?.clone()
    }

    fn run_key(&self, run: &steps::Run) -> Option<EntryKey> {
        if run.rows.len() < 2 {
            return None;
        }
        let first = run.rows.clone().find(|row| {
            self.keys.get(*row).is_some_and(|key| {
                key.as_ref().is_some_and(|key| match key {
                    EntryKey::Notice { text, .. } => steps::kiro_hooks::is_hook_notice(text),
                    _ => true,
                })
            })
        })?;
        self.keys
            .get(first)?
            .clone()
            .map(|key| EntryKey::Steps(Box::new(key)))
    }

    pub(super) fn folded_run_at(&self, row: usize) -> Option<(&steps::Run, EntryKey)> {
        let run = self.run_at(row)?;
        let key = self.run_key(run)?;
        Some((run, key))
    }

    fn rebuild_runs_from_row(&mut self, row: usize, cx: &App) {
        let split = self.runs.partition_point(|run| run.rows.start < row);
        let keep = split.saturating_sub(1);
        let from = self
            .runs
            .get(keep)
            .map_or(row, |run| run.rows.start.min(row));
        let old_runs = self.runs.split_off(keep);
        let entries_len = self.thread.read(cx).shown_entries().len();
        let new_runs = {
            let thread = self.thread.read(cx);
            let entries = thread.shown_entries();
            if from >= entries.len() {
                Vec::new()
            } else {
                steps::runs_of(&entries[from..], &self.waited_tools)
                    .into_iter()
                    .map(|run| steps::Run {
                        kind: run.kind,
                        rows: run.rows.start + from..run.rows.end + from,
                    })
                    .collect::<Vec<_>>()
            }
        };
        let mut transitions = Vec::new();
        for new_run in &new_runs {
            if new_run.rows.len() < 2 {
                continue;
            }
            let Some(start_key) = self.row_key(new_run.rows.start) else {
                continue;
            };
            let old_single = old_runs
                .iter()
                .any(|old| old.rows.start == new_run.rows.start && old.rows.len() == 1);
            if old_single {
                let open = self.disclosed.get(&start_key) == Some(&true);
                transitions.push((EntryKey::Steps(Box::new(start_key)), open));
            }
        }
        for old in &old_runs {
            if old.rows.len() < 2 {
                continue;
            }
            let Some(start_key) = self.row_key(old.rows.start) else {
                continue;
            };
            let new_single = new_runs
                .iter()
                .any(|new| new.rows.start == old.rows.start && new.rows.len() == 1);
            if new_single {
                let steps_key = EntryKey::Steps(Box::new(start_key.clone()));
                let open = self.disclosed.get(&steps_key) == Some(&true);
                transitions.push((start_key, open));
            }
        }
        for (key, open) in transitions {
            self.disclosed.insert(key, open);
        }
        let mut ranges = new_runs
            .iter()
            .map(|run| run.rows.clone())
            .collect::<Vec<_>>();
        for old in &old_runs {
            if old.rows.start < entries_len {
                ranges.push(old.rows.start..old.rows.end.min(entries_len));
            }
        }
        if row < entries_len {
            ranges.push(row..row + 1);
        }
        self.runs.extend(new_runs);
        for range in ranges {
            if range.start < range.end {
                self.list.remeasure_items(range);
            }
        }
    }

    /// Changes the rows as the thread's entries changed, and only those: a session can have
    /// thousands, and streams many chunks a second into the last one.
    fn follow_thread(&mut self, event: &ThreadEvent, cx: &mut Context<Self>) {
        cx.notify();
        match event {
            ThreadEvent::NewEntry(_) => {
                let row = self.keys.len();
                self.list.splice(row..row, 1);
                self.push_key(cx);
                self.rebuild_runs_from_row(row, cx);
                self.sync_row(row, cx);
            }
            ThreadEvent::EntryUpdated(row) => {
                let old_kind = self.run_at(*row).map(|run| run.kind);
                let new_kind = {
                    let thread = self.thread.read(cx);
                    thread
                        .shown_entries()
                        .get(*row)
                        .and_then(|entry| steps::step_kind(entry, &self.waited_tools))
                };
                if old_kind != new_kind {
                    self.rebuild_runs_from_row(*row, cx);
                } else {
                    self.list.remeasure_items(*row..*row + 1);
                }
                self.sync_row(*row, cx);
            }
            ThreadEvent::EntriesRemoved(rows) => {
                self.list.splice(rows.clone(), 0);
                self.keys.drain(rows.clone());
                self.messages.drain(rows.clone());
                self.report_texts.drain(rows.clone());
                self.parsed_texts
                    .retain(|_, parsed| !rows.contains(&parsed.row));
                for parsed in self.parsed_texts.values_mut() {
                    if parsed.row >= rows.end {
                        parsed.row -= rows.len();
                    }
                }
                self.rebuild_runs_from_row(rows.start, cx);
                self.forget_missing_entries();
            }
            ThreadEvent::EntriesReset => {
                let tail = self.stored_tail.take();
                let place = tail
                    .as_ref()
                    .and_then(|tail| self.place_after_load(tail, cx));
                let thoughts = tail.map_or_else(Vec::new, |tail| self.disclosed_thoughts(&tail));
                self.reset_rows(cx);
                self.disclose_thoughts(thoughts, cx);
                self.forget_missing_entries();
                if let Some(place) = place {
                    self.list.scroll_to(place);
                }
            }
            ThreadEvent::QueueChanged
            | ThreadEvent::OptionsChanged
            | ThreadEvent::MessageSent
            | ThreadEvent::SessionChanged { .. }
            | ThreadEvent::StatusChanged
            | ThreadEvent::TitleChanged
            | ThreadEvent::SpawnSession { .. }
            | ThreadEvent::SubagentRanCommand
            | ThreadEvent::WorkingFolderMoved => return,
            ThreadEvent::TurnFinished => self
                .named_files
                .update(cx, |named_files, _| named_files.forget_missing()),
        }
        self.sync_streamed_answer(cx);
        self.sync_opened_subagent(cx);
        cx.emit(TimelineEvent::TextsChanged);
        cx.notify();
    }

    /// Has the answer the agent is writing read as unfinished text, and every other one as it is.
    fn sync_streamed_answer(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let last_reply = thread
            .shown_entries()
            .iter()
            .rev()
            .enumerate()
            .find(|(_, entry)| !matches!(entry, ThreadEntry::User { .. }));
        let written = match last_reply {
            Some((messages_after, ThreadEntry::Assistant { markdown, .. }))
                if thread.status.is_running()
                    // An answer goes on past the messages that joined its turn, but the one
                    // before the message that began a turn is finished.
                    && (messages_after == 0 || self.streamed_answer.as_ref() == Some(markdown)) =>
            {
                Some(markdown.clone())
            }
            Some(_) | None => None,
        };
        if self.streamed_answer == written {
            return;
        }
        if let Some(markdown) = &written {
            markdown.update(cx, |markdown, cx| markdown.set_streaming(true, cx));
        }
        if let Some(markdown) = std::mem::replace(&mut self.streamed_answer, written) {
            markdown.update(cx, |markdown, cx| markdown.set_streaming(false, cx));
        }
    }

    /// Where the user, who scrolled back in the end of a stored conversation, goes on reading now
    /// that all of it is there.
    fn place_after_load(&self, tail: &[ThreadEntry], cx: &App) -> Option<ListOffset> {
        if self.list.is_following_tail() {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let entries = self.thread.read(cx).shown_entries();
        Some(ListOffset {
            item_ix: row_after_load(tail, top.item_ix, entries)?,
            offset_in_item: top.offset_in_item,
        })
    }

    /// The texts of the thoughts the user opened or closed in the end of a stored conversation.
    fn disclosed_thoughts(&self, tail: &[ThreadEntry]) -> Vec<(String, bool)> {
        tail.iter()
            .zip(&self.keys)
            .filter_map(|(entry, key)| match entry {
                ThreadEntry::Thought { text, .. } => {
                    let is_open = self.disclosed.get(key.as_ref()?)?;
                    Some((text.clone(), *is_open))
                }
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => None,
            })
            .collect()
    }

    /// Leaves the thoughts with these texts open or closed in the conversation that was loaded.
    /// The times they are otherwise told apart by are others there.
    fn disclose_thoughts(&mut self, thoughts: Vec<(String, bool)>, cx: &mut Context<Self>) {
        for (stored_text, is_open) in thoughts {
            // Of a long thought only the end is stored.
            let row = self.thread.read(cx).shown_entries().iter().rposition(
                |entry| matches!(entry, ThreadEntry::Thought { text, .. } if text.ends_with(&stored_text)),
            );
            if let Some(row) = row
                && let Some(key) = self.row_key(row)
            {
                self.disclosed.insert(key, is_open);
                self.sync_row(row, cx);
            }
        }
    }

    fn reset_rows(&mut self, cx: &mut Context<Self>) {
        self.keys.clear();
        self.messages.clear();
        self.report_texts.clear();
        self.thoughts_started.clear();
        self.messages_sent.clear();
        self.notices_sent.clear();
        self.parsed_texts.clear();
        self.runs.clear();
        let count = self.thread.read(cx).shown_entries().len();
        self.list
            .reset_with_uniform_height(count + 1, ESTIMATED_ROW_HEIGHT);
        for row in 0..count {
            self.push_key(cx);
            self.sync_row(row, cx);
        }
        self.rebuild_runs_from_row(0, cx);
    }

    /// Notes the key of the first entry that has no row yet.
    fn push_key(&mut self, cx: &App) {
        let key = match self.thread.read(cx).shown_entries().get(self.keys.len()) {
            Some(ThreadEntry::User { text }) => {
                let count = self.messages_sent.entry(text.clone()).or_default();
                let ordinal = *count;
                *count += 1;
                Some(EntryKey::User {
                    text: text.clone(),
                    ordinal,
                })
            }
            Some(ThreadEntry::Notice { text, kind })
                if steps::kiro_hooks::is_hook_notice(text)
                    || (*kind == NoticeKind::Info && text.starts_with("Background job ")) =>
            {
                let count = self.notices_sent.entry(text.clone()).or_default();
                let ordinal = *count;
                *count += 1;
                Some(EntryKey::Notice {
                    text: text.clone(),
                    ordinal,
                })
            }
            Some(ThreadEntry::Tool(tool)) => Some(EntryKey::Tool(tool.id.clone())),
            Some(ThreadEntry::Thought { started, .. }) => {
                let count = self.thoughts_started.entry(*started).or_default();
                let ordinal = *count;
                *count += 1;
                Some(EntryKey::Thought {
                    started: *started,
                    ordinal,
                })
            }
            Some(ThreadEntry::Subagent(id)) => Some(EntryKey::ChildSession(id.clone())),
            Some(
                ThreadEntry::Assistant { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_),
            )
            | None => None,
        };
        self.keys.push(key);
        self.messages.push(None);
        self.report_texts.push(None);
    }

    fn forget_missing_entries(&mut self) {
        let keys = self.keys.iter().flatten().collect::<HashSet<_>>();
        let run_keys = self
            .runs
            .iter()
            .filter_map(|run| self.run_key(run))
            .collect::<HashSet<_>>();
        let is_present = |key: &EntryKey| match key {
            EntryKey::Subagent { tool, .. } => keys.contains(&EntryKey::Tool(tool.clone())),
            EntryKey::Steps(_) => run_keys.contains(key),
            EntryKey::Tool(_)
            | EntryKey::Thought { .. }
            | EntryKey::ChildSession(_)
            | EntryKey::User { .. }
            | EntryKey::Notice { .. } => keys.contains(key),
        };
        self.disclosed.retain(|key, _| is_present(key));
        self.thoughts.retain(|key, _| is_present(key));
        self.card_texts.retain(|(card, _), _| is_present(card));
        self.tool_texts
            .retain(|tool| is_present(&EntryKey::Tool(tool.clone())));
        self.tools
            .retain(|tool| is_present(&EntryKey::Tool(tool.clone())));
    }

    /// Prepares the Markdown a row shows. A running thought shows as plain text: parsing it again
    /// for every chunk would cost more the longer it gets.
    fn sync_row(&mut self, row: usize, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            self.rows_synced += 1;
        }
        let is_plain_report = report::is_plain_report(
            self.thread.read(cx).shown_entries(),
            self.thread.read(cx).harness,
            row,
        );
        if !is_plain_report
            && self
                .report_texts
                .get(row)
                .and_then(Option::as_ref)
                .is_some()
        {
            self.report_texts[row] = None;
        }
        let markdown = match self.thread.read(cx).shown_entries().get(row) {
            Some(ThreadEntry::Assistant { text, .. }) if is_plain_report => {
                let shown = report::shown_report(text);
                report::sync_report_markdown(&mut self.report_texts, row, shown, cx)
            }
            Some(ThreadEntry::Assistant { markdown, .. }) => markdown.clone(),
            Some(ThreadEntry::Thought {
                text,
                duration: Some(_),
                ..
            }) => {
                let Some(key) = self.row_key(row).filter(|key| self.is_expanded(key, false)) else {
                    return;
                };
                match self.thoughts.entry(key) {
                    Entry::Occupied(entry) => entry.get().clone(),
                    Entry::Vacant(entry) => {
                        let text = SharedString::from(text.clone());
                        let markdown = AgentThread::reply_markdown(text, Some(&self.thread), cx);
                        entry.insert(markdown.clone());
                        markdown
                    }
                }
            }
            Some(ThreadEntry::User { text }) => {
                let image_count = self
                    .thread
                    .read(cx)
                    .shown_images(row)
                    .map_or(0, |images| images.len());
                let shown = shown_text(text.as_ref(), image_count);
                // A picture that is reported after its message takes the marker out of the text.
                if self
                    .messages
                    .get(row)
                    .and_then(Option::as_ref)
                    .is_none_or(|message| message.markdown.read(cx).source() != shown.as_ref())
                {
                    let markdown =
                        AgentThread::sent_markdown(shown.clone(), Some(&self.thread), cx);
                    if self.messages.len() <= row {
                        self.messages.resize_with(row + 1, || None);
                    }
                    self.messages[row] = Some(UserMessageText {
                        markdown,
                        is_long: message_is_long(shown.as_ref()),
                        is_open: false,
                    });
                }
                let is_open = self
                    .row_key(row)
                    .is_some_and(|key| self.is_expanded(&key, false));
                if let Some(message) = self.messages.get_mut(row).and_then(Option::as_mut) {
                    message.is_open = is_open;
                }
                let markdown = self
                    .messages
                    .get(row)
                    .and_then(Option::as_ref)
                    .map(|message| message.markdown.clone());
                if let Some(markdown) = markdown {
                    self.watch_parsed(row, &markdown, cx);
                }
                let harness = self.thread.read(cx).harness;
                if !keywords::keyword_letters(harness, shown.as_ref()).is_empty() {
                    self.keyword_shimmer.request();
                }
                return;
            }
            Some(ThreadEntry::Tool(_)) => {
                self.note_running_subagents(row, cx);
                self.sync_card_texts(row, cx);
                self.sync_tool_texts(row, cx);
                return;
            }
            Some(
                ThreadEntry::Thought { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_),
            )
            | None => return,
        };
        self.watch_parsed(row, &markdown, cx);
    }

    fn watch_parsed(&mut self, row: usize, markdown: &Entity<Markdown>, cx: &mut Context<Self>) {
        self.parsed_texts
            .entry(markdown.entity_id())
            .or_insert_with(|| ParsedText {
                row,
                _subscription: cx.observe(markdown, |this, markdown, cx| {
                    if let Some(parsed) = this.parsed_texts.get(&markdown.entity_id()) {
                        this.list.remeasure_items(parsed.row..parsed.row + 1);
                    }
                    cx.emit(TimelineEvent::TextsChanged);
                    cx.notify();
                }),
            });
    }

    fn note_running_subagents(&self, row: usize, cx: &App) {
        let Some(ThreadEntry::Tool(tool)) = self.thread.read(cx).shown_entries().get(row) else {
            return;
        };
        let now = cx.background_executor().now();
        if tool.background
            || matches!(
                tool.status,
                ToolCallStatus::Pending | ToolCallStatus::InProgress
            )
        {
            self.clocks
                .running_for(&EntryKey::Tool(tool.id.clone()), now);
        }
        for subagent in tool
            .reading(ToolEntry::subagents)
            .iter()
            .filter(|subagent| subagent.status == SubagentStatus::Running)
        {
            let key = EntryKey::Subagent {
                tool: tool.id.clone(),
                subagent: subagent.id.clone(),
            };
            self.clocks.running_for(&key, now);
        }
    }

    fn sync_card_texts(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(ThreadEntry::Tool(tool)) = self.thread.read(cx).shown_entries().get(row) else {
            return;
        };
        if tool.kind != ToolKind::SwitchMode {
            return;
        }
        let Some(plan) = tool.plan_text() else {
            return;
        };
        let key = (EntryKey::Tool(tool.id.clone()), CardPart::Plan);
        let markdown = match self.card_texts.entry(key) {
            Entry::Occupied(entry) => {
                let markdown = entry.get().clone();
                if markdown.read(cx).source() != &plan {
                    markdown.update(cx, |markdown, cx| markdown.replace(plan, cx));
                }
                markdown
            }
            Entry::Vacant(entry) => {
                let markdown = AgentThread::reply_markdown(plan, Some(&self.thread), cx);
                entry.insert(markdown.clone());
                markdown
            }
        };
        self.watch_parsed(row, &markdown, cx);
    }

    /// The Markdown in a row that is still being parsed.
    fn unparsed_texts_of(&self, row: usize, cx: &App) -> Vec<Entity<Markdown>> {
        let is_plain_report = {
            let thread = self.thread.read(cx);
            report::is_plain_report(thread.shown_entries(), thread.harness, row)
        };
        let mut texts = match self.thread.read(cx).shown_entries().get(row) {
            Some(ThreadEntry::Assistant { .. }) if is_plain_report => self
                .report_texts
                .get(row)
                .and_then(Option::as_ref)
                .cloned()
                .into_iter()
                .collect(),
            Some(ThreadEntry::Assistant { markdown, .. }) => vec![markdown.clone()],
            Some(ThreadEntry::Thought { .. }) => self
                .row_key(row)
                .and_then(|key| self.thoughts.get(&key).cloned())
                .into_iter()
                .collect(),
            Some(ThreadEntry::Tool(tool)) => self
                .card_texts
                .get(&(EntryKey::Tool(tool.id.clone()), CardPart::Plan))
                .cloned()
                .into_iter()
                .collect(),
            Some(ThreadEntry::User { .. }) => self
                .messages
                .get(row)
                .and_then(Option::as_ref)
                .map(|message| message.markdown.clone())
                .into_iter()
                .collect(),
            Some(
                ThreadEntry::Notice { .. } | ThreadEntry::TurnEnd(_) | ThreadEntry::Subagent(_),
            )
            | None => Vec::new(),
        };
        texts.retain(|markdown| markdown.read(cx).is_parsing());
        texts
    }

    pub(super) fn card_text(&self, card: EntryKey, part: CardPart, cx: &App) -> Option<AnyElement> {
        let markdown = self.card_texts.get(&(card, part))?;
        Some(self.markdown_block(markdown, part, None, cx))
    }

    pub(super) fn markdown_block(
        &self,
        markdown: &Entity<Markdown>,
        part: CardPart,
        copy_id: Option<String>,
        cx: &App,
    ) -> AnyElement {
        let (style, is_copyable) = match part {
            CardPart::Plan | CardPart::Reply | CardPart::Message(_) => (&self.markdown_style, true),
            CardPart::Task => (&self.task_style, false),
            CardPart::Thought(_) => (&self.thought_style, false),
        };
        let is_copyable =
            is_copyable && !attached::starts_with_code_block(markdown.read(cx).source());
        let text = div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(self.agent_markdown(markdown, style, cx));
        if !is_copyable {
            return text.into_any_element();
        }
        let copied = markdown.downgrade();
        copyable(
            copy_id.unwrap_or_else(|| format!("card-text-{}", markdown.entity_id())),
            text,
            move |cx| {
                copied
                    .read_with(cx, |markdown, _| markdown.source().to_string())
                    .unwrap_or_default()
            },
            cx,
        )
        .into_any_element()
    }

    fn shown_list(&self) -> &ListState {
        self.opened
            .as_ref()
            .map_or(&self.list, |opened| &opened.list)
    }

    /// Goes to the end of the transcript and stays there as it grows.
    pub(super) fn follow_end(&mut self, cx: &mut Context<Self>) {
        self.shown_list().set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Whether the end of the transcript is out of sight because the user scrolled back. Rows
    /// below the screen may not have been measured yet, which also says that they are below it.
    pub(super) fn is_scrolled_back(&self) -> bool {
        let list = self.shown_list();
        if list.is_following_tail() {
            return false;
        }
        let viewport = list.viewport_bounds();
        let last_row = list.item_count().saturating_sub(1);
        if viewport.size.height <= px(0.) || list.logical_scroll_top().item_ix > last_row {
            return false;
        }
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        list.bounds_for_item(last_row)
            .is_none_or(|bounds| bounds.bottom() > visible_bottom + px(1.))
    }

    /// Puts the top of `row` at the top of the screen.
    pub(super) fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.shown_list().scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
        cx.notify();
    }

    pub(super) fn scroll_to_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        let row = self
            .thread
            .read(cx)
            .shown_entries()
            .iter()
            .position(|entry| matches!(entry, ThreadEntry::Tool(tool) if tool.id == id));
        if let Some(row) = row {
            self.scroll_to_row(row, cx);
        }
    }

    pub(super) fn scroll_lines(&mut self, lines: f32, window: &Window, cx: &mut Context<Self>) {
        self.scroll_by(window.line_height() * lines, cx);
    }

    /// Scrolls by most of what is in sight, so that the last lines read stay as a hold.
    pub(super) fn scroll_pages(&mut self, pages: f32, cx: &mut Context<Self>) {
        let height = self.shown_list().viewport_bounds().size.height - self.bottom_inset.get();
        self.scroll_by(height * SCROLLED_PAGE_FRACTION * pages, cx);
    }

    fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        let list = self.shown_list();
        let offset = -list.scroll_px_offset_for_scrollbar().y;
        let end = list.max_offset_for_scrollbar().y;
        if distance > px(0.) && offset + distance >= end && self.all_rows_are_measured() {
            self.follow_end(cx);
        } else {
            self.shown_list().scroll_by(distance);
            cx.notify();
        }
    }

    /// Whether the end of the transcript is known; rows far below the screen are not laid out.
    fn all_rows_are_measured(&self) -> bool {
        let list = self.shown_list();
        list.bounds_for_item(list.item_count().saturating_sub(1))
            .is_some()
    }

    /// Goes to the message before the screen's first line, or to the start of the one in sight.
    pub(super) fn scroll_to_previous_prompt(&mut self, cx: &mut Context<Self>) {
        if self.opened.is_some() {
            return;
        }
        let top = self.list.logical_scroll_top();
        let end = if top.offset_in_item > px(0.) {
            top.item_ix + 1
        } else {
            top.item_ix
        };
        let row = prompt_before(self.thread.read(cx).shown_entries(), end).unwrap_or(0);
        self.scroll_to_row(row, cx);
    }

    /// Refreshes the rail from what is on screen: its marks, which of them stand, and
    /// which one is in sight. Nothing is shown for fewer than two messages, for a
    /// conversation that fits the view, or in a window too narrow for the rail beside
    /// the text.
    fn refresh_rail(&mut self, window: &Window, cx: &App) {
        if self.opened.is_some() {
            self.rail_marks.clear();
            self.rail_shown.clear();
            self.rail_active = None;
            self.rail_hovered = None;
            self.rail_preview_due = false;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self.rail_focused = None;
            self._rail_preview_timer = Task::ready(());
            return;
        }
        let viewport = self.list.viewport_bounds();
        self.rail_marks = prompt_marks(self.thread.read(cx));
        let total = self.rail_marks.len();
        let rows: Vec<usize> = self.rail_marks.iter().map(|mark| mark.row).collect();
        let top = self.list.logical_scroll_top();
        let at_end = self.list.is_following_tail()
            || self.list.max_offset_for_scrollbar().y <= px(0.)
            || top.item_ix >= self.list.item_count().saturating_sub(1);
        self.rail_active = if at_end && total > 0 {
            Some(total - 1)
        } else {
            active_prompt(&rows, top.item_ix)
        };
        let fits = {
            // `bounds_for_item(last)` is anchored at the visible bottom whenever
            // following the tail, so it cannot say whether everything fits. The
            // first row can: while it is on screen nothing is scrolled away, and
            // the last row then sits at its content position. The list measures
            // every row, so both bounds are known in this frame.
            let last_row = rows.last().copied().unwrap_or(usize::MAX);
            let visible_bottom = viewport.bottom() - self.bottom_inset.get();
            if std::env::var("PROMPT_RAIL_DEBUG").is_ok() {
                eprintln!(
                    "[rail] render#{} total={total} rows={rows:?} top={top:?} at_end={at_end} following={} active={:?} first={:?} last_user={:?} visible_bottom={visible_bottom:?} keys={} items={}",
                    self.renders,
                    self.list.is_following_tail(),
                    self.rail_active,
                    self.list.bounds_for_item(0),
                    self.list.bounds_for_item(last_row),
                    self.keys.len(),
                    self.list.item_count()
                );
            }
            self.list.bounds_for_item(0).is_some()
                && self
                    .list
                    .bounds_for_item(last_row)
                    .is_some_and(|bounds| bounds.bottom() <= visible_bottom + px(1.))
        };
        let wide = prompt_rail::rail_fits(viewport.size.width);
        if total < 2 || fits || !wide {
            self.rail_shown.clear();
            return;
        }
        let visible = fit_count(
            (viewport.size.height - self.bottom_inset.get()).max(px(0.)),
            cx,
        );
        self.rail_shown = shown_marks(total, visible, self.rail_active);
        if let Some(focused) = self.rail_focused
            && !self.rail_shown.contains(&focused)
        {
            self.rail_focused = None;
        }
        if let Some(hovered) = self.rail_hovered
            && !self.rail_shown.contains(&hovered)
        {
            self.rail_hovered = None;
            self.rail_preview_due = false;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
        }
    }

    fn rail_mark(&self, index: usize) -> Option<&PromptMark> {
        self.rail_marks.iter().find(|mark| mark.index == index)
    }

    fn rail_preview_mark(&self) -> Option<&PromptMark> {
        if let Some(index) = self.rail_focused {
            return self.rail_mark(index);
        }
        if self.rail_preview_due {
            let index = self.rail_hovered?;
            return self.rail_mark(index);
        }
        None
    }

    fn rail_preview_index(&self) -> Option<usize> {
        self.rail_preview_mark().map(|mark| mark.index)
    }

    fn rail_jump(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(mark) = self.rail_mark(index) {
            let row = mark.row;
            self.scroll_to_row(row, cx);
        }
    }

    fn rail_step(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(&first) = self.rail_shown.first() else {
            return;
        };
        let current = self.rail_focused.unwrap_or(first);
        let position = self.rail_shown.iter().position(|&index| index == current);
        let stepped = match (position, next) {
            (Some(at), true) => self.rail_shown.get(at + 1).copied(),
            (Some(at), false) => at
                .checked_sub(1)
                .and_then(|at| self.rail_shown.get(at))
                .copied(),
            (None, true) => self
                .rail_shown
                .iter()
                .copied()
                .find(|&index| index > current),
            (None, false) => self
                .rail_shown
                .iter()
                .copied()
                .rfind(|&index| index < current),
        };
        if let Some(index) = stepped {
            self.rail_focused = Some(index);
            self.rail_hovered = Some(index);
            self.rail_preview_due = true;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
            cx.notify();
        }
    }

    fn rail_take_keyboard(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.rail_return_focus.is_none() {
            self.rail_return_focus = window.focused(cx);
        }
        if self.rail_return_focus.is_none() {
            self.rail_return_focus = self.thread_view_composer_focus.clone();
        }
        self.rail_focused = Some(index);
        self.rail_hovered = Some(index);
        self.rail_preview_due = true;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        self._rail_preview_timer = Task::ready(());
        let handle = self.rail_focus.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    fn rail_leave_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rail_focused = None;
        self.rail_hovered = None;
        self.rail_preview_due = false;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        self._rail_preview_timer = Task::ready(());
        let target = self
            .rail_return_focus
            .take()
            .or_else(|| self.thread_view_composer_focus.clone());
        if let Some(handle) = target {
            window.focus(&handle, cx);
        }
        cx.emit(TimelineEvent::RailEscaped);
        cx.notify();
    }

    fn rail_hover(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        if self.rail_hovered == Some(index) {
            return;
        }
        self.rail_hovered = Some(index);
        self.rail_preview_due = false;
        self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
        let generation = self.rail_hover_generation;
        self._rail_preview_timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(prompt_rail::PREVIEW_DELAY)
                .await;
            this.update_in(cx, |this, _window, cx| {
                if this.rail_hover_generation == generation && this.rail_hovered == Some(index) {
                    this.rail_preview_due = true;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    fn rail_unhover(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        // The preview stands over the mark it previews, so GPUI reports the pointer
        // as having left the mark while it is still on it. Only leave once the
        // pointer is truly off the mark's own bounds.
        let still_on_mark = self
            .rail_mark_bounds
            .get(&index)
            .is_some_and(|bounds| bounds.contains(&window.mouse_position()));
        if still_on_mark {
            return;
        }
        if self.rail_hovered == Some(index) && self.rail_focused != Some(index) {
            self.rail_hovered = None;
            self.rail_preview_due = false;
            self.rail_hover_generation = self.rail_hover_generation.wrapping_add(1);
            self._rail_preview_timer = Task::ready(());
            cx.notify();
        }
    }

    /// Goes to the next message, or to the end after the last one.
    pub(super) fn scroll_to_next_prompt(&mut self, cx: &mut Context<Self>) {
        if self.opened.is_some() {
            return;
        }
        let first = self.list.logical_scroll_top().item_ix + 1;
        let row = self
            .thread
            .read(cx)
            .shown_entries()
            .iter()
            .skip(first)
            .position(|entry| matches!(entry, ThreadEntry::User { .. }));
        match row {
            Some(row) => self.scroll_to_row(first + row, cx),
            None => self.follow_end(cx),
        }
    }

    /// Draws the clocks of running thoughts and subagents again.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let has_clock = thread.children.any_running()
            || thread.has_background_work()
            || thread.retry_line().is_some()
            || thread
                .shown_entries()
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }))
            // The same steps as `live_line` shows as running.
            || steps::running_steps(&thread.status).is_some_and(|is_running| {
                thread
                    .shown_entries()
                    .iter()
                    .rev()
                    .take_while(|entry| !matches!(entry, ThreadEntry::User { .. }))
                    .any(is_running)
            })
            || self.opened_subagent_is_running(cx);
        if has_clock {
            cx.notify();
        }
    }

    /// Whether an entry is open: as the user left it, or else as `open_at_first` says.
    pub(super) fn is_expanded(&self, key: &EntryKey, open_at_first: bool) -> bool {
        self.disclosed.get(key).copied().unwrap_or(open_at_first)
    }

    pub(super) fn toggle(&mut self, key: &EntryKey, is_open: bool, cx: &mut Context<Self>) {
        self.disclosed.insert(key.clone(), !is_open);
        cx.emit(TimelineEvent::TextsChanged);
        if matches!(key, EntryKey::Steps(_)) {
            if let Some(index) = self
                .runs
                .iter()
                .position(|run| self.run_key(run).as_ref() == Some(key))
            {
                let rows = self.runs[index].rows.clone();
                if !is_open {
                    self.list.pause_following_tail();
                }
                self.list.remeasure_items(rows);
            }
            cx.notify();
            return;
        }
        let row = self.keys.iter().position(|row| row.as_ref() == Some(key));
        if let Some(row) = row {
            if matches!(key, EntryKey::User { .. }) {
                if let Some(message) = self.messages.get_mut(row).and_then(Option::as_mut) {
                    message.is_open = !is_open;
                }
                if !is_open {
                    self.list.pause_following_tail();
                } else {
                    let top = self.list.logical_scroll_top();
                    if top.item_ix > row || (top.item_ix == row && top.offset_in_item > px(0.)) {
                        self.list.scroll_to(ListOffset {
                            item_ix: row,
                            offset_in_item: px(0.),
                        });
                    }
                }
                self.list.remeasure_items(row..row + 1);
                self.sync_row(row, cx);
                cx.notify();
                return;
            }
            if !is_open {
                // What was opened stays under the pointer instead of making way for its end.
                self.list.pause_following_tail();
            }
            self.list.remeasure_items(row..row + 1);
            self.sync_row(row, cx);
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn entry_key(&self, index: usize) -> Option<EntryKey> {
        if let Some((run, key)) = self.folded_run_at(index)
            && run.rows.start == index
        {
            return Some(key);
        }
        self.row_key(index)
    }

    #[cfg(test)]
    pub(crate) fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.entry_key(index) {
            let is_open = self.is_entry_expanded(index, cx);
            self.toggle(&key, is_open, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_entry_expanded(&self, index: usize, _cx: &App) -> bool {
        if let Some((run, key)) = self.folded_run_at(index)
            && run.rows.start == index
        {
            return self.is_expanded(&key, false);
        }
        self.row_key(index)
            .is_some_and(|key| self.is_expanded(&key, false))
    }

    fn show_keyword_animation(&self, index: usize, cx: &mut Context<Self>) {
        let (harness, shown) = {
            let thread = self.thread.read(cx);
            let Some(ThreadEntry::User { text }) = thread.shown_entries().get(index) else {
                return;
            };
            let image_count = thread.shown_images(index).map_or(0, |images| images.len());
            (thread.harness, shown_text(text.as_ref(), image_count))
        };
        let Some(message) = self.messages.get(index).and_then(Option::as_ref) else {
            return;
        };
        let rows = (message.is_long && !message.is_open).then_some(FOLDED_MESSAGE_ROWS as usize);
        if !keyword_paint::has_keyword_in_view(harness, shown.as_ref(), rows) {
            return;
        }
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            weak.update(cx, |this, cx| this.shimmer_visible_keywords(index, cx))
                .ok();
        });
    }

    fn shimmer_visible_keywords(&self, index: usize, cx: &mut Context<Self>) {
        if self.list.item_is_above_viewport(index) == Some(true)
            || self.list.item_is_below_viewport(index) == Some(true)
        {
            return;
        }
        let id = cx.entity_id();
        let weak = cx.weak_entity();
        self.keyword_shimmer.show(id, weak, cx);
    }

    fn render_timeline_row(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some((run, key)) = self.folded_run_at(index)
            && run.rows.start != index
            && !self.is_expanded(&key, false)
        {
            return div().into_any_element();
        }
        self.show_keyword_animation(index, cx);
        for markdown in self.unparsed_texts_of(index, cx) {
            markdown.update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
        }
        let thread = self.thread.clone();
        let thread = thread.read(cx);
        let entries = thread.shown_entries();
        let row = match entries.get(index) {
            Some(entry) => self.render_entry(index, entry, window, cx),
            None => v_flex()
                .pb(px(24.))
                .children(self.render_start_state(cx))
                .children(self.render_generating(cx))
                .children(self.render_last_turn_footer(cx))
                .into_any_element(),
        };
        let follows_subagent = index > 0
            && matches!(entries.get(index), Some(ThreadEntry::Subagent(_)))
            && matches!(entries.get(index - 1), Some(ThreadEntry::Subagent(_)));
        let top_gap = if index == 0 {
            design::FIRST_BLOCK_GAP
        } else if follows_subagent || self.in_open_run(index) {
            px(0.)
        } else {
            design::BLOCK_GAP
        };
        let content = design::column()
            .px(design::COLUMN_INSET)
            .debug_selector(|| format!("timeline-row-content-{index}"))
            .pt(top_gap)
            .child(row);
        let timeline = cx.weak_entity();
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(design::COLUMN_MARGIN)
            .debug_selector(|| format!("timeline-row-{index}"))
            .child(
                right_click_menu(("timeline-row-menu", index))
                    .trigger(move |_, _, _| content)
                    .maybe_menu(move |window, cx| {
                        timeline
                            .update(cx, |this, cx| this.row_menu(index, window, cx))
                            .ok()
                    }),
            )
            .into_any_element()
    }

    fn in_open_run(&self, index: usize) -> bool {
        self.folded_run_at(index)
            .is_some_and(|(run, key)| run.rows.start != index && self.is_expanded(&key, false))
    }

    fn render_step_words(
        &self,
        index: usize,
        line: &steps::LineText,
        location: Option<&PathWithPosition>,
        cx: &App,
    ) -> AnyElement {
        let error = ui::danger_color(cx);
        let words = |text: SharedString, failed: Option<Range<usize>>| {
            div()
                .min_w_0()
                .truncate()
                .child(StyledText::new(text).with_highlights(failed.map(|range| {
                    (
                        range,
                        HighlightStyle {
                            color: Some(error),
                            ..HighlightStyle::default()
                        },
                    )
                })))
        };
        let (label, failed) = line.label_and_failed();
        let Some((location, (verb, file))) = location.zip(label.split_once(' ')) else {
            return words(line.text.clone(), line.failed_range.clone())
                .agent_text(AgentText::Message, cx)
                .into_any_element();
        };
        h_flex()
            .agent_text(AgentText::Message, cx)
            .min_w_0()
            .child(
                div()
                    .flex_none()
                    .mr(px(4.))
                    .child(SharedString::from(verb.to_string())),
            )
            .child(self.render_location(index, location, words(file.to_string().into(), None), cx))
            .children(
                failed.map(|(text, range)| words(text.to_string().into(), Some(range)).flex_none()),
            )
            .into_any_element()
    }

    fn render_tool_single(
        &self,
        index: usize,
        tool: &ToolEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = EntryKey::Tool(tool.id.clone());
        let opened = self.is_expanded(&key, false);
        let prepared = self.tools.prepare(
            None,
            ToolLook::of(self.thread.read(cx).harness),
            tool,
            opened,
        );
        let note = (tool.background || tool.failure.is_some()).then(|| {
            h_flex()
                .flex_none()
                .gap(px(8.))
                .children(prepared.summary.detail.clone().map(|detail| {
                    div()
                        .debug_selector(move || format!("thread-tool-detail-{index}"))
                        .child(tool_detail(detail))
                }))
                .children(self.render_background_time(index, tool, cx))
                .into_any_element()
        });
        let line = self.render_step_line(
            index,
            index..index + 1,
            format!("thread-tool-header-{index}"),
            SharedString::from(format!("tool-{}", tool.id)),
            Some(key),
            opened,
            prepared.summary.location.clone(),
            note,
            cx,
        );
        let is_edit = steps::is_edit(tool);
        let sections = self.render_tool_sections(index, tool, &prepared, None, window, cx);
        // The line only counts the step, so what it was about is said once it is open, unless
        // the box says it with the command.
        let title = (opened && !is_edit && !(prepared.summary.command && sections.is_some()))
            .then(|| self.render_tool_title(index, tool, &prepared.summary, cx));
        let body = (sections.is_some() || title.is_some()).then(|| {
            let content = v_flex()
                .w_full()
                .min_w_0()
                .children(title)
                .children(sections);
            if is_edit {
                div().mt(px(8.)).child(content)
            } else {
                on_rail(content, ui::separator_color(cx)).mt(px(8.))
            }
        });
        v_flex()
            .debug_selector(move || format!("thread-tool-{index}"))
            .w_full()
            .min_w_0()
            .child(line)
            .children(body)
            .into_any_element()
    }

    fn thought_content(&self, index: usize, text: &str, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let parsed = self
            .row_key(index)
            .and_then(|key| self.thoughts.get(&key))
            .filter(|markdown| !markdown.read(cx).is_parsing());
        match parsed {
            Some(markdown) => self
                .agent_markdown(markdown, &self.thought_style, cx)
                .into_any_element(),
            None => div()
                .w_full()
                .min_w_0()
                .agent_text(AgentText::Message, cx)
                .text_color(colors.text_muted)
                .child(text.trim().to_string())
                .into_any_element(),
        }
    }

    fn render_steps_line(
        &self,
        index: usize,
        run: &steps::Run,
        key: &EntryKey,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_open = self.is_expanded(key, false);
        self.render_step_line(
            index,
            run.rows.clone(),
            format!("thread-steps-{index}"),
            SharedString::from(format!("steps-{index}")),
            Some(key.clone()),
            is_open,
            None,
            None,
            cx,
        )
        .into_any_element()
    }

    fn render_step_on_rail(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &Window,
        cx: &Context<Self>,
        top_gap: bool,
    ) -> AnyElement {
        let content = match entry {
            ThreadEntry::Tool(tool) => {
                let row = self.render_tool_step_row(index, tool, window, cx);
                v_flex()
                    .debug_selector(move || format!("thread-tool-{index}"))
                    .w_full()
                    .min_w_0()
                    .child(row)
                    .into_any_element()
            }
            ThreadEntry::Thought { text, duration, .. } => {
                self.render_thought_step_row(index, text, *duration, cx)
            }
            ThreadEntry::Notice { text, kind } => {
                render_notice_row(index, text, *kind, &self.pulses, cx)
            }
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => div().into_any_element(),
        };
        let rail = on_rail(content, ui::separator_color(cx));
        let rail = if top_gap { rail.mt(px(8.)) } else { rail };
        rail.into_any_element()
    }

    fn render_notice_single(
        &self,
        index: usize,
        text: &SharedString,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = self.row_key(index);
        let opened = key.as_ref().is_some_and(|key| self.is_expanded(key, false));
        let line = self.render_step_line(
            index,
            index..index + 1,
            format!("thread-steps-{index}"),
            SharedString::from(format!("notice-line-{index}")),
            key,
            opened,
            None,
            None,
            cx,
        );
        let body = opened.then(|| {
            on_rail(
                v_flex().w_full().min_w_0().pb(px(8.)).child(
                    div()
                        .debug_selector(move || format!("notice-text-{index}"))
                        .w_full()
                        .min_w_0()
                        .agent_text(AgentText::Message, cx)
                        .text_color(cx.theme().colors().text_muted)
                        .child(text.to_string()),
                ),
                ui::separator_color(cx),
            )
            .debug_selector(move || format!("notice-body-{index}"))
            .mt(px(4.))
            .into_any_element()
        });
        v_flex()
            .w_full()
            .min_w_0()
            .child(line)
            .children(body)
            .into_any_element()
    }

    fn keyword_highlights(
        &self,
        harness: Harness,
        letters: Vec<KeywordLetter>,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        keyword_paint::animated_keyword_highlights(harness, letters, self.keyword_shimmer.phase())
    }

    #[cfg(test)]
    pub(crate) fn keyword_shimmer_running(&self) -> bool {
        self.keyword_shimmer.is_running()
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_entry(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if let Some((run, key)) = self.folded_run_at(index) {
            if run.rows.start == index {
                let line = self.render_steps_line(index, run, &key, cx);
                let opened = self.is_expanded(&key, false);
                let step = opened.then(|| self.render_step_on_rail(index, entry, window, cx, true));
                return v_flex()
                    .w_full()
                    .min_w_0()
                    .child(line)
                    .children(step)
                    .into_any_element();
            }
            if self.is_expanded(&key, false) {
                return self.render_step_on_rail(index, entry, window, cx, false);
            }
            return div().into_any_element();
        }
        if steps::step_kind(entry, &self.waited_tools).is_some() {
            return match entry {
                ThreadEntry::Tool(tool) => self.render_tool_single(index, tool, window, cx),
                ThreadEntry::Thought { text, .. } => self.render_thought_single(index, text, cx),
                ThreadEntry::Notice { text, .. } => self.render_notice_single(index, text, cx),
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => div().into_any_element(),
            };
        }
        match entry {
            ThreadEntry::User { text } => {
                let message = self.messages.get(index).and_then(Option::as_ref);
                let is_long = message.is_some_and(|message| message.is_long);
                let is_open = message.is_some_and(|message| message.is_open);
                let shown_images = self
                    .thread
                    .read(cx)
                    .shown_images(index)
                    .filter(|images| !images.is_empty());
                let image_count = shown_images.map_or(0, |images| images.len());
                let shown = shown_text(text.as_ref(), image_count);
                let has_text = !shown.trim().is_empty();
                let harness = self.thread.read(cx).harness;
                let body = match message {
                    Some(message) => {
                        let letters = keywords::keyword_letters(harness, shown.as_ref());
                        div()
                            .debug_selector(move || format!("message-text-{index}"))
                            .w_full()
                            .min_w_0()
                            .child(
                                self.agent_markdown(&message.markdown, &self.markdown_style, cx)
                                    .text_highlights(self.keyword_highlights(harness, letters)),
                            )
                            .into_any_element()
                    }
                    None => {
                        let letters = keywords::keyword_letters(harness, shown.as_ref());
                        div()
                            .debug_selector(move || format!("message-text-{index}"))
                            .w_full()
                            .min_w_0()
                            .child(
                                StyledText::new(shown)
                                    .with_highlights(self.keyword_highlights(harness, letters)),
                            )
                            .into_any_element()
                    }
                };
                let body = if is_long && !is_open {
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .max_h(AgentText::Message.row_height(cx) * FOLDED_MESSAGE_ROWS)
                        .child(body)
                        .into_any_element()
                } else {
                    body
                };
                let images = shown_images.map(|images| {
                    sent_images(index, images).max_w(relative(design::BUBBLE_MAX_FRACTION))
                });
                let key = self.row_key(index);
                let toggle = is_long.then(|| {
                    let selector = if is_open {
                        format!("show-less-{index}")
                    } else {
                        format!("show-more-{index}")
                    };
                    let label = if is_open { "Show less" } else { "Show more" };
                    let key = key.clone();
                    div()
                        .id(SharedString::from(format!("message-toggle-{index}")))
                        .debug_selector(move || selector)
                        .w_full()
                        .pt(px(8.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(key) = key.as_ref() {
                                this.toggle(key, is_open, cx);
                            }
                        }))
                        .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                });
                let group = SharedString::from(format!("user-row-{index}"));
                let bubble = has_text.then(|| {
                    let copied = text.clone();
                    div()
                        .relative()
                        .max_w(relative(design::BUBBLE_MAX_FRACTION))
                        .min_w_0()
                        .child(
                            ui::raised_card(design::BUBBLE_RADIUS, cx)
                                .border_0()
                                .debug_selector(move || format!("thread-bubble-{index}"))
                                .min_w_0()
                                .w_full()
                                .px(px(14.))
                                .py(px(10.))
                                .agent_text(AgentText::Message, cx)
                                .text_color(design::message_color(cx))
                                .child(body)
                                .children(toggle),
                        )
                        .child(
                            div().absolute().top(px(10.)).right_full().mr(px(8.)).child(
                                copy_button(("copy-user", index), copied)
                                    .visible_on_hover(group.clone()),
                            ),
                        )
                });
                v_flex()
                    .w_full()
                    .min_w_0()
                    .items_end()
                    .gap(px(8.))
                    .group(group)
                    .when(has_text, |this| this.pb(px(8.)))
                    .children(images)
                    .children(bubble)
                    .into_any_element()
            }
            ThreadEntry::Assistant { text, markdown } => {
                self.render_assistant(index, text, markdown, cx)
            }
            ThreadEntry::Thought { text, .. } => self.render_thought_single(index, text, cx),
            ThreadEntry::Tool(tool) => self.render_tool_and_files(index, tool, window, cx),
            ThreadEntry::Subagent(session_id) => self.render_child_session(index, session_id, cx),
            ThreadEntry::TurnEnd(stats) => self
                .render_turn_footer(index, Some(stats), cx)
                .unwrap_or_else(|| gpui::Empty.into_any_element()),
            ThreadEntry::Notice { text, kind } => {
                render_notice_row(index, text, *kind, &self.pulses, cx)
            }
        }
    }

    fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        match &thread.status {
            // What is there of the conversation already shows, and the composer says the rest.
            ThreadStatus::Starting if thread.stored_tail().is_some() => None,
            ThreadStatus::Starting if !self.starting_visible(cx) => None,
            ThreadStatus::Starting => Some(self.render_starting(thread.harness, cx)),
            ThreadStatus::Failed(reason) => {
                Some(render_failure(reason.clone(), FailureKind::Failed, cx))
            }
            ThreadStatus::Closed(reason) => {
                Some(render_failure(reason.clone(), FailureKind::Closed, cx))
            }
            _ => None,
        }
    }

    /// The placeholder while the agent starts: a few lines where its first answer will be, breathing
    /// unless the user asked macOS to reduce motion.
    fn render_starting(&self, harness: Harness, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let label: SharedString = if !thread.has_agent_command() && shell_environment::is_slow(cx) {
            SharedString::new_static("Waiting for your shell to start…")
        } else {
            format!("Starting {}…", harness.name()).into()
        };
        let fill = ui::raised_fill(cx);
        let lines = [0.92, 0.78, 0.55].into_iter().map(|width| {
            self.pulses
                .bar(fill, GLASS_RADIUS_XSMALL)
                .h(px(10.))
                .w(relative(width))
        });
        v_flex()
            .debug_selector(|| "thread-starting".into())
            .w_full()
            .gap(px(8.))
            .child(
                Label::new(label)
                    .size(LabelSize::Small)
                    .color(Color::Placeholder),
            )
            .children(lines)
            .into_any_element()
    }
}

/// The row of `entries` that shows what `row` of `tail` did, which is the end of the same
/// conversation. Agents do not replay every row, so it is found by the messages and tools near it.
fn row_after_load(tail: &[ThreadEntry], row: usize, entries: &[ThreadEntry]) -> Option<usize> {
    let row_of = |anchor: usize| match tail.get(anchor)? {
        ThreadEntry::Tool(tool) => entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::Tool(other) if other.id == tool.id)),
        ThreadEntry::User { .. } => {
            let is_message = |entry: &ThreadEntry| matches!(entry, ThreadEntry::User { .. });
            let later = tail
                .iter()
                .skip(anchor + 1)
                .filter(|entry| is_message(entry));
            entries
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, entry)| is_message(entry))
                .nth(later.count())
                .map(|(row, _)| row)
        }
        ThreadEntry::Assistant { .. }
        | ThreadEntry::Thought { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_)
        | ThreadEntry::Subagent(_) => None,
    };
    (0..=row)
        .rev()
        .find_map(|anchor| Some(row_of(anchor)? + row - anchor))
        .or_else(|| {
            (row + 1..tail.len())
                .find_map(|anchor| Some(row_of(anchor)?.saturating_sub(anchor - row)))
        })
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        self.keyword_shimmer.frame_begun();
        self.pulses.clear();
        self.permission_prompts.read(cx).forget_places();
        let text_metrics = TextMetrics::current(window, cx);
        let text_size_changed = self
            .text_metrics
            .is_some_and(|previous| previous != text_metrics);
        self.text_metrics = Some(text_metrics);
        if text_size_changed {
            self.list.remeasure();
            if let Some(opened) = &self.opened {
                opened.list.remeasure();
            }
        }
        self.markdown_style = markdown_style(AgentText::Message, window, cx);
        self.thought_style = thought_style(window, cx);
        self.task_style = task_style(window, cx);
        let timeline = div()
            .id("thread-timeline")
            .debug_selector(|| "thread-timeline".into())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .children(self.link_menu.as_ref().map(LinkMenu::render));
        if let Some(subagent) = self.render_opened_subagent(window, cx) {
            return timeline.child(subagent);
        }
        let empty_harness = {
            let thread = self.thread.read(cx);
            (thread.shown_entries().is_empty() && matches!(thread.status, ThreadStatus::Idle))
                .then_some(thread.harness)
        };
        let bottom_inset = self.bottom_inset.get();
        self.refresh_rail(window, cx);
        let rail = self.render_prompt_rail(window, cx);
        timeline
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, index, window, cx| {
                        this.render_timeline_row(index, window, cx)
                    }),
                )
                .size_full()
                .min_w_0()
                .min_h_0()
                .pb(self.bottom_inset.get()),
            )
            .when_some(empty_harness, |this, harness| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom(bottom_inset)
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(render_empty(harness)),
                )
            })
            .children(rail)
            .child(self.render_scrollbar("thread-scrollbar", self.list.clone(), window, cx))
    }
}

impl Timeline {
    /// The rail with one mark for each of the user's messages, at the right edge of the
    /// conversation, left of the scrollbar, and its preview beside it.
    fn render_prompt_rail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.rail_shown.is_empty() {
            return None;
        }
        let viewport = self.list.viewport_bounds();
        if viewport.size.width <= px(0.) || viewport.size.height <= px(0.) {
            return None;
        }
        let rail_x = viewport.right() - SCROLLBAR_WIDTH - prompt_rail::RAIL_WIDTH;
        let rail_height = (viewport.size.height - self.bottom_inset.get()).max(px(0.));
        let mark_height = AgentText::Message.row_height(cx);
        let step = mark_height + prompt_rail::MARK_GAP;
        let total_height = step * (self.rail_shown.len() as f32) - prompt_rail::MARK_GAP;
        let top_pad = ((rail_height - total_height) / 2.).max(px(0.));
        let colors = cx.theme().colors();
        let strong = ui::strong_text(cx);
        let muted = colors.text_muted;
        self.rail_mark_bounds = self
            .rail_shown
            .iter()
            .enumerate()
            .map(|(at, &index)| {
                let top = viewport.top() + top_pad + step * (at as f32);
                (
                    index,
                    Bounds::from_corners(
                        point(rail_x, top),
                        point(rail_x + prompt_rail::RAIL_WIDTH, top + mark_height),
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let mut marks: Vec<AnyElement> = Vec::with_capacity(self.rail_shown.len());
        for &index in &self.rail_shown {
            let is_active = self.rail_active == Some(index);
            let is_focused = self.rail_focused == Some(index);
            let is_hovered = self.rail_hovered == Some(index);
            let line_color = if is_active || is_focused {
                strong
            } else if is_hovered {
                muted
            } else {
                colors.border_variant
            };
            let inner = div()
                .w(if is_active {
                    prompt_rail::RAIL_WIDTH * 0.85
                } else {
                    prompt_rail::RAIL_WIDTH * 0.6
                })
                .h(px(2.))
                .border_b_1()
                .border_color(line_color);
            let inner = if is_focused {
                inner.debug_selector(|| "prompt-rail-focused".into())
            } else if is_active {
                inner.debug_selector(|| "prompt-rail-active".into())
            } else {
                inner
            };
            let mark = div()
                .id(("prompt-rail-mark", index))
                .debug_selector(move || format!("prompt-rail-mark-{index}"))
                .w(prompt_rail::RAIL_WIDTH)
                .h(mark_height)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    if *hovered {
                        this.rail_hover(index, window, cx);
                    } else {
                        this.rail_unhover(index, window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.rail_jump(index, cx);
                        this.rail_take_keyboard(index, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(inner)
                .into_any_element();
            marks.push(mark);
        }
        let preview = match (
            self.rail_preview_mark(),
            self.rail_preview_index()
                .and_then(|i| self.rail_shown.iter().position(|&shown| shown == i)),
        ) {
            (Some(mark), Some(at)) => {
                let element = prompt_rail::render_preview(mark, cx);
                let center_y = viewport.top() + top_pad + step * (at as f32) + mark_height / 2.;
                Some(
                    div()
                        .absolute()
                        .left(rail_x - prompt_rail::PREVIEW_GAP - prompt_rail::PREVIEW_MAX_WIDTH)
                        .top(center_y)
                        .child(element)
                        .into_any_element(),
                )
            }
            _ => None,
        };
        let rail = div()
            .debug_selector(|| "prompt-rail".into())
            .absolute()
            .left(rail_x)
            .top(viewport.top() + top_pad)
            .w(prompt_rail::RAIL_WIDTH)
            .flex()
            .flex_col()
            .gap(prompt_rail::MARK_GAP)
            .key_context("PromptRail")
            .track_focus(&self.rail_focus)
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| this.rail_step(true, cx)))
            .on_action(
                cx.listener(|this, _: &menu::SelectPrevious, _, cx| this.rail_step(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                if let Some(index) = this.rail_focused {
                    this.rail_jump(index, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                this.rail_leave_keyboard(window, cx)
            }))
            .children(marks)
            .into_any_element();
        match preview {
            Some(preview) => Some(div().child(rail).child(preview).into_any_element()),
            None => Some(rail),
        }
    }

    /// Ends above the composer, which floats over the transcript.
    pub(super) fn render_scrollbar(
        &self,
        id: &'static str,
        list: ListState,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .top_0()
            .right_0()
            .bottom(self.bottom_inset.get())
            .w(SCROLLBAR_WIDTH)
            .vertical_scrollbar_for(
                &TimelineScroll {
                    list,
                    bottom_inset: self.bottom_inset.clone(),
                },
                window,
                cx,
            )
            .into_any_element()
    }
}

/// The transcript for its scrollbar. A list leaves the room under its last row out of how far it
/// scrolls, and the scrollbar would then not reach the end.
#[derive(Clone)]
struct TimelineScroll {
    list: ListState,
    bottom_inset: Rc<Cell<Pixels>>,
}

impl ScrollableHandle for TimelineScroll {
    fn max_offset(&self) -> Point<Pixels> {
        let offset = self.list.max_offset_for_scrollbar();
        let last_row = self.list.item_count().saturating_sub(1);
        let below_viewport = if offset.y > px(0.) {
            offset.y
        } else if let Some(last_row) = self.list.bounds_for_item(last_row) {
            let scrolled = -self.list.scroll_px_offset_for_scrollbar().y;
            last_row.bottom() + scrolled - self.list.viewport_bounds().bottom()
        } else {
            return offset;
        };
        point(
            offset.x,
            (below_viewport + self.bottom_inset.get()).max(px(0.)),
        )
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.list.set_offset_from_scrollbar(offset);
    }

    fn offset(&self) -> Point<Pixels> {
        self.list.scroll_px_offset_for_scrollbar()
    }

    fn viewport(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    fn drag_started(&self) {
        // A row that came while the end was on screen may never have been laid out. Without a
        // height it would be out of the thumb's reach.
        self.list
            .clone()
            .with_uniform_item_height(ESTIMATED_ROW_HEIGHT)
            .scrollbar_drag_started();
    }

    fn drag_ended(&self) {
        self.list.scrollbar_drag_ended();
    }
}

use failure::retry_button;

/// The short note at the end of a tool call's line, such as how long a command took.
pub(super) fn tool_detail(detail: SharedString) -> AnyElement {
    Label::new(detail)
        .size(LabelSize::Small)
        .color(Color::Placeholder)
        .into_any_element()
}

pub(super) fn on_rail(content: impl IntoElement, border: Hsla) -> Div {
    div().w_full().min_w_0().pl(px(7.)).child(
        div()
            .w_full()
            .min_w_0()
            .border_l_1()
            .border_color(border)
            .pl(px(16.))
            .child(content),
    )
}

fn waited_tools(thread: &AgentThread) -> HashSet<SharedString> {
    thread
        .permissions
        .iter()
        .filter(|permission| is_in_transcript(thread, permission))
        .map(|permission| permission.tool_call_id.clone())
        .collect()
}

fn changed_tool_rows(
    thread: &AgentThread,
    before: &HashSet<SharedString>,
    after: &HashSet<SharedString>,
) -> Vec<usize> {
    let changed = before
        .symmetric_difference(after)
        .cloned()
        .collect::<HashSet<_>>();
    if changed.is_empty() {
        return Vec::new();
    }
    thread
        .shown_entries()
        .iter()
        .enumerate()
        .filter_map(|(row, entry)| match entry {
            ThreadEntry::Tool(tool) if changed.contains(&tool.id) => Some(row),
            _ => None,
        })
        .collect()
}

/// Thoughts read as an aside: smaller and paler than an answer.
fn thought_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Message, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    style
}

fn task_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Message, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    style.heading_level_metrics = None;
    if let Some(levels) = &mut style.heading_level_styles {
        for level in [
            &mut levels.h1,
            &mut levels.h2,
            &mut levels.h3,
            &mut levels.h4,
            &mut levels.h5,
            &mut levels.h6,
        ]
        .into_iter()
        .flatten()
        {
            level.font_size = Some(AgentText::Message.size(cx).into());
            level.line_height = Some(AgentText::Message.line_height(cx));
        }
    }
    style
}

#[cfg(test)]
fn keyword_highlights(letters: Vec<KeywordLetter>) -> Vec<(Range<usize>, HighlightStyle)> {
    letters
        .into_iter()
        .map(|letter| {
            (
                letter.range,
                HighlightStyle {
                    color: Some(letter.color),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_highlights_paint_each_letter_its_colour() {
        let letters = keywords::keyword_letters(Harness::ClaudeCode, "ultrathink");
        let highlights = keyword_highlights(letters.clone());
        assert_eq!(highlights.len(), letters.len());
        for ((range, style), letter) in highlights.iter().zip(&letters) {
            assert_eq!(*range, letter.range);
            assert_eq!(style.color, Some(letter.color));
        }
        assert!(keyword_highlights(Vec::new()).is_empty());
    }
}
