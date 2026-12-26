//! The transcript of a session: one row per entry, of which only those on screen are drawn. It is
//! a view of its own, drawn again only when the transcript or how it is shown changed.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, ElementId, Entity, EntityId, EventEmitter,
    FocusHandle, FollowMode, HighlightStyle, Hsla, ListAlignment, ListOffset, ListState, Pixels,
    Point, SharedString, StyledText, Subscription, Window, list, point, px, relative,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{
    GLASS_RADIUS_MEDIUM, GLASS_RADIUS_XSMALL, ScrollableHandle, VisibleOnHover as _,
    WithScrollbar as _, prelude::*, right_click_menu,
};
use util::paths::PathWithPosition;

use super::{
    TextMetrics,
    attachments::{sent_files, sent_images, shown_text},
    child_session_view::{OpenedSubagent, SubagentClocks},
    code_blocks::{MAX_SHOWN_LINES, PreparedOutput, copy_button, copyable, render_output},
    file_cards,
    format::{format_duration, line_counts, thought_preview},
    links::{self, NamedFiles},
    named,
    permission_prompts::{PermissionPrompts, is_in_transcript},
    pictures::render_pictures,
    pulse::Pulses,
    steps,
    tool_body::{ToolCache, ToolLook},
    turn::prompt_before,
};
use crate::{
    RetrySession, design,
    harness::Harness,
    text_style::{AgentText, StyledAgentText as _, markdown_style},
    thread::{
        AgentFile, AgentThread, SubagentStatus, ThreadEntry, ThreadEvent, ThreadStatus, ToolEntry,
        ToolOutput,
        keywords::{self, KeywordLetter},
    },
};

/// How far past the screen the timeline lays out rows, so scrolling a little
/// shows rows that are ready.
pub(super) const TIMELINE_OVERDRAW: f32 = 1000.;
/// How high the scrollbar takes a row to be that was not laid out yet.
const ESTIMATED_ROW_HEIGHT: Pixels = px(60.);
/// Room for the scrollbar's track, over the margin beside the rows.
const SCROLLBAR_WIDTH: Pixels = px(14.);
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

type AnswerFiles = ((usize, usize), Rc<[AgentFile]>);

pub(crate) enum TimelineEvent {
    OpenedSubagent(Option<EntryKey>),
    TextsChanged,
    /// A picture or a video to show beside the conversation.
    OpenFile(std::path::PathBuf),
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
    /// The files of each answer, with the length of its text and the number of files sent with it.
    text_files: RefCell<HashMap<EntityId, AnswerFiles>>,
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
    card_texts: HashMap<CardKey, Entity<Markdown>>,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    pub(super) tools: ToolCache,
    pub(super) pulses: Pulses,
    pub(super) opened: Option<OpenedSubagent>,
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
        cx: &mut Context<Self>,
    ) -> Self {
        // Entries nobody was told of yet are counted here, and must not be heard of again.
        thread.update(cx, |thread, cx| thread.publish(cx));
        let list = ListState::new(0, ListAlignment::Top, px(TIMELINE_OVERDRAW));
        let named_files = cx.new(|_| NamedFiles::default());
        let existing_waited_tools = waited_tools(thread.read(cx));
        let subscriptions = vec![
            cx.subscribe(&thread, |this, _, event, cx| this.follow_thread(event, cx)),
            cx.observe(&thread, |this, thread, cx| {
                this.sync_streamed_answer(cx);
                let (waited, changed, status, retry) = {
                    let thread = thread.read(cx);
                    let waited = waited_tools(thread);
                    let changed = changed_tool_rows(thread, &this.waited_tools, &waited);
                    (waited, changed, thread.status.clone(), thread.retry_line())
                };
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
        let stored_tail = thread.read(cx).stored_tail().cloned();
        let mut this = Self {
            thread,
            list,
            keys: Vec::new(),
            runs: Vec::new(),
            waited_tools: existing_waited_tools,
            messages: Vec::new(),
            text_files: RefCell::default(),
            stored_tail,
            thoughts_started: HashMap::default(),
            messages_sent: HashMap::default(),
            notices_sent: HashMap::default(),
            disclosed: HashMap::default(),
            thoughts: HashMap::default(),
            card_texts: HashMap::default(),
            permission_prompts,
            tools: ToolCache::default(),
            pulses,
            opened: None,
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
            #[cfg(test)]
            renders: 0,
            #[cfg(test)]
            rows_synced: 0,
            _subscriptions: subscriptions,
        };
        this.reset_rows(cx);
        this.sync_streamed_answer(cx);
        this.list.set_follow_mode(FollowMode::Tail);
        this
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
                key.as_ref()
                    .is_some_and(|key| !matches!(key, EntryKey::Notice { .. }))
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
            Some(ThreadEntry::Notice {
                text,
                is_error: false,
            }) if text.starts_with("Background job ") => {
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
        let markdown = match self.thread.read(cx).shown_entries().get(row) {
            Some(ThreadEntry::Assistant { markdown, .. }) => markdown.clone(),
            Some(ThreadEntry::Thought {
                text,
                duration: Some(_),
                ..
            }) => {
                let Some(key) = self.row_key(row).filter(|key| self.is_expanded(key, false)) else {
                    return;
                };
                match self.thoughts.get(&key) {
                    Some(markdown) => markdown.clone(),
                    None => {
                        let text = SharedString::from(text.clone());
                        let markdown = cx.new(|cx| Markdown::new(text, None, None, cx));
                        self.thoughts.insert(key, markdown.clone());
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
                    let markdown = cx.new(|cx| Markdown::new_text(shown.clone(), cx));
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
                return;
            }
            Some(ThreadEntry::Tool(_)) => {
                self.note_running_subagents(row, cx);
                return self.sync_card_texts(row, cx);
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
        // The output of a refused plan is what the agent tells its model about the refusal.
        let proposed = tool
            .raw_input
            .as_ref()
            .and_then(|input| input.get("plan"))
            .and_then(|plan| plan.as_str())
            .map(|plan| SharedString::from(plan.to_string()));
        let Some(plan) = proposed
            .or_else(|| tool.output.as_ref().and_then(ToolOutput::as_ref).cloned())
            .filter(|plan| !plan.trim().is_empty())
        else {
            return;
        };
        let key = (EntryKey::Tool(tool.id.clone()), CardPart::Plan);
        let markdown = match self.card_texts.get(&key) {
            Some(markdown) => {
                let markdown = markdown.clone();
                if markdown.read(cx).source() != &plan {
                    markdown.update(cx, |markdown, cx| markdown.replace(plan, cx));
                }
                markdown
            }
            None => {
                let markdown = cx.new(|cx| Markdown::new(plan, None, None, cx));
                self.card_texts.insert(key, markdown.clone());
                markdown
            }
        };
        self.watch_parsed(row, &markdown, cx);
    }

    /// The Markdown in a row that is still being parsed.
    fn unparsed_texts_of(&self, row: usize, cx: &App) -> Vec<Entity<Markdown>> {
        let mut texts = match self.thread.read(cx).shown_entries().get(row) {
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

    fn agent_markdown(
        &self,
        markdown: &Entity<Markdown>,
        style: &MarkdownStyle,
        cx: &App,
    ) -> MarkdownElement {
        let directory = self.thread.read(cx).directory.clone();
        let named_files = self.named_files.clone();
        let named_from = directory.clone();
        MarkdownElement::new(markdown.clone(), style.clone())
            .on_url_click(move |url, window, cx| links::open(&url, &directory, window, cx))
            .on_code_span_link(move |code, cx| {
                NamedFiles::link(&named_files, code, &named_from, cx)
            })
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

    pub(super) fn searchable_texts(&self, cx: &App) -> Vec<(usize, Entity<Markdown>)> {
        if let Some(opened) = &self.opened {
            let mut texts = Vec::new();
            if let Some(task) = opened.texts.get(&CardPart::Task) {
                texts.push((super::child_session_view::TASK_ROW, task.markdown.clone()));
            }
            let mut messages = opened
                .texts
                .iter()
                .filter_map(|(part, text)| match part {
                    CardPart::Message(place) => Some((
                        super::child_session_view::TASK_ROW + 1 + *place,
                        text.markdown.clone(),
                    )),
                    _ => None,
                })
                .collect::<Vec<_>>();
            messages.sort_by_key(|(row, _)| *row);
            texts.extend(messages);
            if let Some(reply) = opened.texts.get(&CardPart::Reply) {
                texts.push((
                    super::child_session_view::TASK_ROW + 1 + opened.entry_count + 1,
                    reply.markdown.clone(),
                ));
            }
            return texts;
        }
        let thread = self.thread.read(cx);
        let entries = thread.shown_entries();
        let mut texts = Vec::new();
        for (row, entry) in entries.iter().enumerate() {
            let markdown = match entry {
                ThreadEntry::User { .. } => self
                    .messages
                    .get(row)
                    .and_then(Option::as_ref)
                    .map(|message| message.markdown.clone()),
                ThreadEntry::Assistant { markdown, .. } => {
                    if thread.harness == Harness::Omp
                        && crate::thread::omp::is_command_report(entries, row)
                    {
                        None
                    } else {
                        Some(markdown.clone())
                    }
                }
                ThreadEntry::Tool(tool) => self
                    .card_texts
                    .get(&(EntryKey::Tool(tool.id.clone()), CardPart::Plan))
                    .cloned(),
                ThreadEntry::Thought { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => None,
            };
            if let Some(markdown) = markdown {
                texts.push((row, markdown));
            }
        }
        texts
    }

    fn searchable_markdown(&self, row: usize, cx: &App) -> Option<Entity<Markdown>> {
        self.searchable_texts(cx)
            .into_iter()
            .find(|(found, _)| *found == row)
            .map(|(_, markdown)| markdown)
    }

    pub(super) fn row_in_sight(&self, row: usize) -> bool {
        let list = self.shown_list();
        let viewport = list.viewport_bounds();
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        list.bounds_for_item(row)
            .is_some_and(|bounds| bounds.bottom() > viewport.top() && bounds.top() < visible_bottom)
    }

    pub(super) fn reveal_text(&mut self, row: usize, source_index: usize, cx: &mut Context<Self>) {
        let key = self.row_key(row);
        let should_open = self.opened.is_none()
            && match self.thread.read(cx).shown_entries().get(row) {
                Some(ThreadEntry::User { .. }) => self
                    .messages
                    .get(row)
                    .and_then(Option::as_ref)
                    .is_some_and(|message| message.is_long && !message.is_open),
                Some(ThreadEntry::Tool(tool)) if tool.kind == ToolKind::SwitchMode => {
                    let key = EntryKey::Tool(tool.id.clone());
                    self.card_texts.contains_key(&(key.clone(), CardPart::Plan))
                        && !self.is_expanded(&key, false)
                }
                _ => false,
            };
        if should_open && let Some(key) = key {
            self.disclosed.insert(key.clone(), true);
            if matches!(key, EntryKey::User { .. })
                && let Some(message) = self.messages.get_mut(row).and_then(Option::as_mut)
            {
                message.is_open = true;
            }
            self.list.remeasure_items(row..row + 1);
            self.sync_row(row, cx);
        }
        if !self.row_in_sight(row) {
            self.scroll_to_row(row, cx);
        } else {
            self.shown_list().pause_following_tail();
            cx.notify();
        }
        if let Some(markdown) = self.searchable_markdown(row, cx) {
            markdown.update(cx, |markdown, cx| {
                markdown.request_scroll_to_source_index_at_top(source_index, cx)
            });
        }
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
            || (matches!(thread.status, ThreadStatus::Working { .. })
                // The same steps as `live_line` shows as running.
                && thread
                    .shown_entries()
                    .iter()
                    .rev()
                    .take_while(|entry| !matches!(entry, ThreadEntry::User { .. }))
                    .any(steps::is_unfinished))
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
        for markdown in self.unparsed_texts_of(index, cx) {
            markdown.update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
        }
        let thread = self.thread.clone();
        let thread = thread.read(cx);
        let row = match thread.shown_entries().get(index) {
            Some(entry) => self.render_entry(index, entry, window, cx),
            None => v_flex()
                .pb_6()
                .children(self.render_start_state(cx))
                .children(self.render_generating(cx))
                .children(self.render_last_turn_footer(cx))
                .into_any_element(),
        };
        let top_gap = if index == 0 {
            design::FIRST_BLOCK_GAP
        } else if self.in_open_run(index) {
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

    fn live_line(&self, rows: &Range<usize>, cx: &App) -> Option<(SharedString, Duration)> {
        let thread = self.thread.read(cx);
        if !matches!(thread.status, ThreadStatus::Working { .. }) {
            return None;
        }
        let entries = thread.shown_entries();
        // A step that ends before an earlier one does not finish the line.
        let last = entries
            .get(rows.clone())?
            .iter()
            .rev()
            .find(|entry| steps::is_unfinished(entry))?;
        // What an earlier turn left open does not run any more.
        if entries
            .get(rows.end..)?
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::User { .. }))
        {
            return None;
        }
        let words = steps::live_words(last)?;
        let now = cx.background_executor().now();
        let elapsed = match last {
            ThreadEntry::Tool(tool) => self
                .clocks
                .running_for(&EntryKey::Tool(tool.id.clone()), now),
            ThreadEntry::Thought { started, .. } => now.saturating_duration_since(*started),
            _ => return None,
        };
        Some((words, elapsed))
    }

    fn render_step_line(
        &self,
        index: usize,
        rows: Range<usize>,
        selector: String,
        id: SharedString,
        key: Option<EntryKey>,
        is_open: bool,
        location: Option<PathWithPosition>,
        note: Option<AnyElement>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let colors = cx.theme().colors();
        let inner = match self.live_line(&rows, cx) {
            Some((words, elapsed)) => h_flex()
                .debug_selector(|| "thread-live-step".into())
                .gap(px(6.))
                .items_center()
                .min_w_0()
                .child(self.pulses.spinner(IconSize::Small, Color::Muted, cx))
                .child(
                    div()
                        .agent_text(AgentText::Message, cx)
                        .min_w_0()
                        .truncate()
                        .child(words),
                )
                .when(elapsed >= SHORTEST_SHOWN_THOUGHT, |this| {
                    this.child(
                        Label::new(format_duration(elapsed))
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .flex_none(),
                    )
                })
                .child(
                    div().flex_none().child(
                        Icon::new(if is_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Medium)
                        .color(Color::Placeholder),
                    ),
                )
                .into_any_element(),
            None => {
                let thread = self.thread.read(cx);
                let line = steps::line_text(thread.shown_entries(), rows, &thread.directory);
                let words = self.render_step_words(index, &line, location.as_ref(), cx);
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .child(words)
                    .children(line.counts.map(|(added, removed)| {
                        div().flex_none().child(line_counts(added, removed))
                    }))
                    .children(note)
                    .child(
                        div().flex_none().child(
                            Icon::new(if is_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::Medium)
                            .color(Color::Placeholder),
                        ),
                    )
                    .into_any_element()
            }
        };
        h_flex()
            .id(id)
            .debug_selector(move || selector)
            .w_full()
            .min_w_0()
            .gap(px(6.))
            .items_center()
            .cursor_pointer()
            .text_color(colors.text_muted)
            .hover(|style| style.text_color(colors.text))
            .when_some(key, |this, key| {
                this.on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, is_open, cx)))
            })
            .child(inner)
    }

    fn render_step_words(
        &self,
        index: usize,
        line: &steps::LineText,
        location: Option<&PathWithPosition>,
        cx: &App,
    ) -> AnyElement {
        let error = design::failure_color(cx);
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
                .gap_2()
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
                on_rail(content, cx.theme().colors().border_variant).mt(px(8.))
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

    fn render_thought_body(&self, index: usize, text: &str, cx: &Context<Self>) -> AnyElement {
        let content = self.thought_content(index, text, cx);
        on_rail(
            v_flex().w_full().min_w_0().pb_2().child(content),
            cx.theme().colors().border_variant,
        )
        .debug_selector(move || format!("thread-thought-body-{index}"))
        .mt(px(4.))
        .into_any_element()
    }

    fn render_thought_single(&self, index: usize, text: &str, cx: &Context<Self>) -> AnyElement {
        let own_key = self.row_key(index);
        let opened = own_key
            .as_ref()
            .is_some_and(|key| self.is_expanded(key, false));
        let line = self.render_step_line(
            index,
            index..index + 1,
            format!("thread-thought-{index}"),
            SharedString::from(format!("thread-thought-{index}")),
            own_key,
            opened,
            None,
            None,
            cx,
        );
        let body = opened.then(|| self.render_thought_body(index, text, cx));
        v_flex()
            .w_full()
            .min_w_0()
            .child(line)
            .children(body)
            .into_any_element()
    }

    fn render_thought_step_row(
        &self,
        index: usize,
        text: &str,
        duration: Option<Duration>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = self.row_key(index);
        let opened = key.as_ref().is_some_and(|key| self.is_expanded(key, false));
        let running = duration.is_none();
        let icon = if running {
            self.pulses
                .icon(IconName::ToolThink, IconSize::Medium, Color::Muted, cx)
                .into_any_element()
        } else {
            Icon::new(IconName::ToolThink)
                .size(IconSize::Medium)
                .color(Color::Muted)
                .into_any_element()
        };
        let preview = thought_preview(text);
        let label = match preview {
            Some(preview) => div()
                .debug_selector(move || format!("thread-thought-preview-{index}"))
                .child(
                    Label::new(preview)
                        .size(LabelSize::Default)
                        .color(Color::Muted)
                        .truncate(),
                ),
            None => div().child(
                Label::new("Thought".to_string())
                    .size(LabelSize::Default)
                    .color(Color::Muted)
                    .truncate(),
            ),
        };
        let detail = duration
            .filter(|duration| *duration >= SHORTEST_SHOWN_THOUGHT)
            .map(|duration| {
                div().flex_none().child(
                    Label::new(format_duration(duration))
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
            });
        let row = h_flex()
            .id(SharedString::from(format!("thread-thought-{index}")))
            .debug_selector(move || format!("thread-thought-{index}"))
            .w_full()
            .min_w_0()
            .min_h(px(28.))
            .gap_2()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(key) = key.as_ref() {
                    this.toggle(key, opened, cx);
                }
            }))
            .child(icon)
            .child(div().flex_1().min_w_0().child(label))
            .children(detail);
        let body = opened.then(|| self.render_thought_body(index, text, cx));
        v_flex()
            .w_full()
            .min_w_0()
            .child(row)
            .children(body)
            .into_any_element()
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
            ThreadEntry::Notice { text, is_error } => render_notice_row(index, text, *is_error),
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => div().into_any_element(),
        };
        let rail = on_rail(content, cx.theme().colors().border_variant);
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
                v_flex().w_full().min_w_0().pb_2().child(
                    div()
                        .debug_selector(move || format!("notice-text-{index}"))
                        .w_full()
                        .min_w_0()
                        .agent_text(AgentText::Message, cx)
                        .text_color(cx.theme().colors().text_muted)
                        .child(text.to_string()),
                ),
                cx.theme().colors().border_variant,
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

    fn render_entry(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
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
                                    .text_highlights(keyword_highlights(letters)),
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
                                StyledText::new(shown.clone())
                                    .with_highlights(keyword_highlights(letters)),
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
                let images = shown_images.map(|images| sent_images(index, images));
                let timeline = cx.weak_entity();
                let files = sent_files(
                    index,
                    &shown,
                    &self.thread.read(cx).directory,
                    Rc::new(move |path, _, cx| {
                        timeline
                            .update(cx, |_, cx| cx.emit(TimelineEvent::OpenFile(path)))
                            .ok();
                    }),
                );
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
                        .pt_1()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(key) = key.as_ref() {
                                this.toggle(key, is_open, cx);
                            }
                        }))
                        .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                });
                let bubble = has_text.then(|| {
                    ui::raised_card(design::BUBBLE_RADIUS, cx)
                        .border_color(gpui::transparent_black())
                        .debug_selector(move || format!("thread-bubble-{index}"))
                        .min_w_0()
                        .max_w_full()
                        .px(px(14.))
                        .py(px(10.))
                        .agent_text(AgentText::Message, cx)
                        .text_color(colors.text)
                        .child(body)
                        .children(toggle)
                });
                v_flex()
                    .w_full()
                    .min_w_0()
                    .items_end()
                    .when(has_text, |this| this.pb_2())
                    .child(
                        v_flex()
                            .items_end()
                            .gap_2()
                            .max_w(relative(design::BUBBLE_MAX_FRACTION))
                            .min_w_0()
                            .children(images)
                            .children(files)
                            .children(bubble),
                    )
                    .into_any_element()
            }
            ThreadEntry::Assistant { text, .. }
                if self.thread.read(cx).harness == Harness::Omp
                    && crate::thread::omp::is_command_report(
                        self.thread.read(cx).shown_entries(),
                        index,
                    ) =>
            {
                div()
                    .w_full()
                    .child(render_output(
                        format!("report-{index}"),
                        &PreparedOutput::new(text.clone().into(), MAX_SHOWN_LINES),
                        cx,
                    ))
                    .into_any_element()
            }
            ThreadEntry::Assistant { text, markdown } => {
                let images = self.thread.read(cx).answer_images(index);
                let pictures = (!images.is_empty())
                    .then(|| render_pictures(&format!("answer-{index}"), images));
                let files = self.answer_files(index, text, markdown.entity_id(), cx);
                let cards = self.file_cards(&format!("answer-{index}"), &files, cx);
                let has_attachments = pictures.is_some() || cards.is_some();
                if text.is_empty() && has_attachments {
                    return v_flex()
                        .w_full()
                        .gap_2()
                        .children(pictures)
                        .children(cards)
                        .into_any_element();
                }
                let answer = self.agent_markdown(markdown, &self.markdown_style, cx);
                let copied = markdown.downgrade();
                let message = copyable(
                    format!("answer-{}", markdown.entity_id()),
                    div().w_full().min_w_0().overflow_hidden().child(answer),
                    move |cx| {
                        copied
                            .read_with(cx, |markdown, _| markdown.source().to_string())
                            .unwrap_or_default()
                    },
                    cx,
                );
                if !has_attachments {
                    return message.into_any_element();
                }
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(message)
                    .children(pictures)
                    .children(cards)
                    .into_any_element()
            }
            ThreadEntry::Thought { text, .. } => self.render_thought_single(index, text, cx),
            ThreadEntry::Tool(tool) => {
                let step = self.render_tool(index, tool, window, cx);
                if !tool.has_files() {
                    return step;
                }
                let directory = self.thread.read(cx).directory.clone();
                let files = file_cards::resolved(
                    tool.files
                        .iter()
                        .chain(tool.reading(ToolEntry::sent_files).iter())
                        .cloned(),
                    &directory,
                );
                let cards = self.file_cards(&format!("tool-{}", tool.id), &files, cx);
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(step)
                    .children(cards)
                    .into_any_element()
            }
            ThreadEntry::Subagent(session_id) => self.render_child_session(index, session_id, cx),
            ThreadEntry::TurnEnd(stats) => self
                .render_turn_footer(index, Some(stats), cx)
                .unwrap_or_else(|| gpui::Empty.into_any_element()),
            ThreadEntry::Notice { text, is_error } => render_notice_row(index, text, *is_error),
        }
    }

    /// The files of an answer: those that came with it, and those its text names.
    fn answer_files(
        &self,
        index: usize,
        text: &str,
        markdown: EntityId,
        cx: &App,
    ) -> Rc<[AgentFile]> {
        let thread = self.thread.read(cx);
        let sent = thread.answer_files(index);
        // Reading the text again for every frame would cost more the longer it gets.
        let key = (text.len(), sent.len());
        if let Some((known, files)) = self.text_files.borrow().get(&markdown)
            && *known == key
        {
            return files.clone();
        }
        let directory = thread.directory.clone();
        let files: Rc<[AgentFile]> = file_cards::resolved(
            sent.iter()
                .cloned()
                .chain(file_cards::files_in_text(text, &directory)),
            &directory,
        )
        .into();
        self.text_files
            .borrow_mut()
            .insert(markdown, (key, files.clone()));
        files
    }

    fn file_cards(
        &self,
        prefix: &str,
        files: &[AgentFile],
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let is_working = matches!(self.thread.read(cx).status, ThreadStatus::Working { .. });
        file_cards::render_file_cards(prefix, files, is_working, cx.weak_entity())
    }

    fn render_start_state(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        match &thread.status {
            // What is there of the conversation already shows, and the composer says the rest.
            ThreadStatus::Starting if thread.stored_tail().is_some() => None,
            ThreadStatus::Starting => Some(self.render_starting(thread.harness, cx)),
            ThreadStatus::Failed(reason) => Some(render_failure(reason.clone(), cx)),
            ThreadStatus::Closed(reason) => Some(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex_none().mt_0p5().child(
                            Icon::new(IconName::Info)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(reason.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(retry_button())
                    .into_any_element(),
            ),
            ThreadStatus::Idle if thread.shown_entries().is_empty() => {
                Some(render_empty(thread.harness))
            }
            _ => None,
        }
    }

    /// The placeholder while the agent starts: a few lines where its first answer will be, breathing
    /// unless the user asked macOS to reduce motion.
    fn render_starting(&self, harness: Harness, cx: &App) -> AnyElement {
        let fill = cx.theme().colors().element_background;
        let lines = [0.92, 0.78, 0.55].into_iter().map(|width| {
            self.pulses
                .bar(fill, GLASS_RADIUS_XSMALL)
                .h(px(10.))
                .w(relative(width))
        });
        v_flex()
            .debug_selector(|| "thread-starting".into())
            .w_full()
            .gap_2()
            .child(
                Label::new(format!("Starting {}…", harness.name()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .children(lines)
            .into_any_element()
    }
}

fn render_notice_row(index: usize, text: &SharedString, is_error: bool) -> AnyElement {
    let (icon, icon_size, label_size, color) = if is_error {
        (
            IconName::XCircle,
            IconSize::Small,
            LabelSize::Small,
            Color::Error,
        )
    } else {
        (
            IconName::Info,
            IconSize::Medium,
            LabelSize::Default,
            Color::Muted,
        )
    };
    let group = SharedString::from(format!("notice-{index}"));
    h_flex()
        .group(group.clone())
        .items_start()
        .w_full()
        .min_w_0()
        .gap_2()
        .when(!is_error, |this| this.min_h(px(28.)).items_center())
        .child(
            div()
                .flex_none()
                .when(is_error, |this| this.mt_0p5())
                .child(Icon::new(icon).size(icon_size).color(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .debug_selector(move || format!("notice-text-{index}"))
                .child(Label::new(text.clone()).size(label_size).color(color)),
        )
        .when(is_error, |this| {
            this.child(
                named(
                    format!("copy-notice-{index}"),
                    copy_button(("copy-notice", index), text.clone()),
                )
                .visible_on_hover(group),
            )
        })
        .into_any_element()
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
            .overflow_hidden();
        if let Some(subagent) = self.render_opened_subagent(window, cx) {
            return timeline.child(subagent);
        }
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
            .child(self.render_scrollbar("thread-scrollbar", self.list.clone(), window, cx))
    }
}

impl Timeline {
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

fn render_empty(harness: Harness) -> AnyElement {
    v_flex()
        .debug_selector(|| "thread-empty".into())
        .w_full()
        .items_center()
        .gap_1()
        .py_8()
        .child(
            Icon::new(harness.icon())
                .size(IconSize::Medium)
                .color(Color::Muted),
        )
        .child(Label::new(format!("Ask {} anything", harness.name())))
        .child(
            Label::new("Type below; / lists commands, @ adds files.")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// Why the agent failed, with a way to start it again and to copy the message for a bug report.
fn render_failure(reason: SharedString, cx: &App) -> AnyElement {
    let status = cx.theme().status();
    ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
        .v_flex()
        .debug_selector(|| "thread-failure".into())
        .w_full()
        .my_2()
        .p_3()
        .gap_2()
        .border_color(status.error_border)
        .child(
            h_flex()
                .items_start()
                .gap_2()
                .child(
                    div().flex_none().mt_0p5().child(
                        Icon::new(IconName::XCircle)
                            .size(IconSize::Small)
                            .color(Color::Error),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(reason.clone()).size(LabelSize::Small)),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .justify_end()
                .child(named(
                    "copy-failure",
                    Button::new("copy-failure", "Copy")
                        .label_size(LabelSize::Small)
                        .start_icon(Icon::new(IconName::Copy).size(IconSize::Small))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(reason.to_string()))
                        }),
                ))
                .child(retry_button()),
        )
        .into_any_element()
}

fn retry_button() -> impl IntoElement {
    named(
        "retry-session",
        Button::new("retry-session", "Retry")
            .style(ButtonStyle::Filled)
            .label_size(LabelSize::Small)
            .start_icon(Icon::new(IconName::RotateCw).size(IconSize::Small))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(RetrySession), cx)),
    )
}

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

pub(super) fn activity_line(
    id: impl Into<ElementId>,
    icon: AnyElement,
    label: SharedString,
    trailing: Option<AnyElement>,
    expanded: Option<bool>,
    command: bool,
    cx: &App,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .w_full()
        .min_w_0()
        .min_h(px(28.))
        .gap_2()
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(if command {
            Label::new(label)
                .size(LabelSize::Small)
                .buffer_font(cx)
                .color(Color::Muted)
                .flex_1()
                .truncate()
        } else {
            Label::new(label)
                .size(LabelSize::Default)
                .color(Color::Muted)
                .flex_1()
                .truncate()
        })
        .children(trailing)
        .children(expanded.map(|expanded| {
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::Medium)
            .color(Color::Placeholder)
        }))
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
