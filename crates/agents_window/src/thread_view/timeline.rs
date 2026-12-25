//! The transcript of a session: one row per entry, of which only those on screen are drawn. It is
//! a view of its own, drawn again only when the transcript or how it is shown changed.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::ToolKind;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, ElementId, Entity, EntityId, FollowMode,
    FontWeight, HighlightStyle, ListAlignment, ListOffset, ListState, Pixels, Point, Rems,
    SharedString, StyledText, Subscription, Window, list, point, px, rems,
};
use markdown::{Markdown, MarkdownElement, MarkdownStyle};
use theme::ActiveTheme as _;
use ui::{
    GLASS_RADIUS_MEDIUM, GLASS_RADIUS_SMALL, GLASS_RADIUS_XSMALL, ScrollableHandle,
    VisibleOnHover as _, WithScrollbar as _, prelude::*, right_click_menu,
};

use super::{
    TIMELINE_WIDTH, TextMetrics,
    code_blocks::{MAX_SHOWN_LINES, PreparedOutput, copy_button, copyable, render_output},
    format::{format_duration, subagent_model_line, subagent_stats},
    links, named,
    permission_prompts::PermissionPrompts,
    pulse::Pulses,
    tool_body::{PreparedSubagent, ToolCache, ToolLook},
    turn::prompt_before,
};
use crate::{
    RetrySession,
    harness::Harness,
    text_style::{AgentText, StyledAgentText as _, markdown_style},
    thread::{
        AgentThread, SubagentStatus, ThreadEntry, ThreadEvent, ThreadStatus,
        child_sessions::ChildEntry,
        keywords::{self, KeywordLetter},
    },
};

/// How far past the screen the timeline lays out rows, so scrolling a little
/// shows rows that are ready.
const TIMELINE_OVERDRAW: f32 = 1000.;
/// How high the scrollbar takes a row to be that was not laid out yet.
const ESTIMATED_ROW_HEIGHT: Pixels = px(60.);
/// Room for the scrollbar's track, over the margin beside the rows.
const SCROLLBAR_WIDTH: Pixels = px(14.);
const SHORTEST_SHOWN_THOUGHT: Duration = Duration::from_secs(1);
/// How much of a thought shows while it is being written.
const THOUGHT_PREVIEW_HEIGHT: Rems = rems(12.);
/// How much of the end of a running thought is laid out, which is more than its preview shows.
const THOUGHT_PREVIEW_BYTES: usize = 8 * 1024;
/// How much the start of that moves at once, as each move wraps the lines anew.
const THOUGHT_PREVIEW_STEP: usize = 4 * 1024;
/// How much of the visible height a page key scrolls by.
const SCROLLED_PAGE_FRACTION: f32 = 0.9;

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

pub(crate) struct Timeline {
    pub(super) thread: Entity<AgentThread>,
    /// One row per thread entry, then a row for how the session started or ended and what it
    /// changed.
    pub(crate) list: ListState,
    /// The key of each entry that can be opened, for as many entries as the thread told of.
    keys: Vec<Option<EntryKey>>,
    /// What the rows show of a stored conversation until all of it is there.
    stored_tail: Option<Rc<[ThreadEntry]>>,
    /// How many thoughts started at each instant.
    thoughts_started: HashMap<Instant, usize>,
    /// Whether the user left an entry open or closed, for those that were clicked. The others are
    /// open only while they matter.
    disclosed: HashMap<EntryKey, bool>,
    /// The finished thoughts that are or were open, as Markdown.
    pub(super) thoughts: HashMap<EntryKey, Entity<Markdown>>,
    card_texts: HashMap<CardKey, Entity<Markdown>>,
    pub(super) permission_prompts: Entity<PermissionPrompts>,
    pub(super) tools: ToolCache,
    pub(super) pulses: Pulses,
    /// The height at the end of the timeline that other views float over; its last row scrolls
    /// clear of it.
    bottom_inset: Rc<Cell<Pixels>>,
    /// The style of the answers, worked out once per drawing of the timeline.
    markdown_style: MarkdownStyle,
    thought_style: MarkdownStyle,
    task_style: MarkdownStyle,
    text_metrics: Option<TextMetrics>,
    parsed_texts: HashMap<EntityId, ParsedText>,
    /// The answer that is still being written.
    streamed_answer: Option<Entity<Markdown>>,
    /// The status the last row shows.
    shown_status: ThreadStatus,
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
        cx: &mut Context<Self>,
    ) -> Self {
        // Entries nobody was told of yet are counted here, and must not be heard of again.
        thread.update(cx, |thread, cx| thread.publish(cx));
        let list = ListState::new(0, ListAlignment::Top, px(TIMELINE_OVERDRAW));
        let subscriptions = vec![
            cx.subscribe(&thread, |this, _, event, cx| this.follow_thread(event, cx)),
            cx.observe(&thread, |this, thread, cx| {
                this.sync_streamed_answer(cx);
                let status = &thread.read(cx).status;
                if this.shown_status != *status {
                    this.shown_status = status.clone();
                    let last_row = this.keys.len();
                    this.list.remeasure_items(last_row..last_row + 1);
                    cx.notify();
                }
            }),
            cx.observe(&permission_prompts, |_, _, cx| cx.notify()),
        ];
        let shown_status = thread.read(cx).status.clone();
        let stored_tail = thread.read(cx).stored_tail().cloned();
        let mut this = Self {
            thread,
            list,
            keys: Vec::new(),
            stored_tail,
            thoughts_started: HashMap::default(),
            disclosed: HashMap::default(),
            thoughts: HashMap::default(),
            card_texts: HashMap::default(),
            permission_prompts,
            tools: ToolCache::default(),
            pulses,
            bottom_inset,
            markdown_style: MarkdownStyle::default(),
            thought_style: MarkdownStyle::default(),
            task_style: MarkdownStyle::default(),
            text_metrics: None,
            parsed_texts: HashMap::default(),
            streamed_answer: None,
            shown_status,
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

    /// Changes the rows as the thread's entries changed, and only those: a session can have
    /// thousands, and streams many chunks a second into the last one.
    fn follow_thread(&mut self, event: &ThreadEvent, cx: &mut Context<Self>) {
        match event {
            ThreadEvent::NewEntry => {
                let row = self.keys.len();
                self.list.splice(row..row, 1);
                self.push_key(cx);
                self.sync_row(row, cx);
            }
            ThreadEvent::EntryUpdated(row) => {
                self.list.remeasure_items(*row..*row + 1);
                self.sync_row(*row, cx);
            }
            ThreadEvent::EntriesRemoved(rows) => {
                self.list.splice(rows.clone(), 0);
                self.keys.drain(rows.clone());
                self.parsed_texts
                    .retain(|_, parsed| !rows.contains(&parsed.row));
                for parsed in self.parsed_texts.values_mut() {
                    if parsed.row >= rows.end {
                        parsed.row -= rows.len();
                    }
                }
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
            | ThreadEvent::TurnFinished
            | ThreadEvent::SpawnSession { .. } => return,
        }
        self.sync_streamed_answer(cx);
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
                && let Some(key) = self.entry_key(row)
            {
                self.disclosed.insert(key, is_open);
                self.sync_row(row, cx);
            }
        }
    }

    fn reset_rows(&mut self, cx: &mut Context<Self>) {
        self.keys.clear();
        self.thoughts_started.clear();
        self.parsed_texts.clear();
        let count = self.thread.read(cx).shown_entries().len();
        self.list
            .reset_with_uniform_height(count + 1, ESTIMATED_ROW_HEIGHT);
        for row in 0..count {
            self.push_key(cx);
            self.sync_row(row, cx);
        }
    }

    /// Notes the key of the first entry that has no row yet.
    fn push_key(&mut self, cx: &App) {
        let key = match self.thread.read(cx).shown_entries().get(self.keys.len()) {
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
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_),
            )
            | None => None,
        };
        self.keys.push(key);
    }

    fn forget_missing_entries(&mut self) {
        let keys = self.keys.iter().flatten().collect::<HashSet<_>>();
        let is_present = |key: &EntryKey| match key {
            EntryKey::Subagent { tool, .. } => keys.contains(&EntryKey::Tool(tool.clone())),
            EntryKey::Tool(_) | EntryKey::Thought { .. } | EntryKey::ChildSession(_) => {
                keys.contains(key)
            }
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
                let Some(key) = self
                    .entry_key(row)
                    .filter(|key| self.is_expanded(key, false))
                else {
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
            Some(ThreadEntry::Tool(_) | ThreadEntry::Subagent(_)) => {
                return self.sync_card_texts(row, cx);
            }
            Some(
                ThreadEntry::User { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_),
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
                    cx.notify();
                }),
            });
    }

    fn sync_card_texts(&mut self, row: usize, cx: &mut Context<Self>) {
        for (key, changed) in self.card_texts_of(row, cx) {
            let markdown = match (self.card_texts.get(&key), changed) {
                (Some(markdown), Some(text)) => {
                    let markdown = markdown.clone();
                    markdown.update(cx, |markdown, cx| markdown.replace(text, cx));
                    markdown
                }
                (Some(markdown), None) => markdown.clone(),
                (None, Some(text)) => {
                    let markdown = cx.new(|cx| Markdown::new(text, None, None, cx));
                    self.card_texts.insert(key, markdown.clone());
                    markdown
                }
                (None, None) => continue,
            };
            self.watch_parsed(row, &markdown, cx);
        }
    }

    fn card_texts_of(&self, row: usize, cx: &App) -> Vec<(CardKey, Option<SharedString>)> {
        let thread = self.thread.read(cx);
        let changed = |key: &CardKey, text: &str| {
            self.card_texts
                .get(key)
                .is_none_or(|markdown| markdown.read(cx).source().as_ref() != text)
        };
        let shared = |key: CardKey, text: &SharedString| {
            let source = changed(&key, text).then(|| text.clone());
            (key, source)
        };
        let mut texts = Vec::new();
        match thread.shown_entries().get(row) {
            Some(ThreadEntry::Tool(tool)) => {
                if tool.kind == ToolKind::SwitchMode
                    && let Some(plan) = &tool.output
                    && !plan.trim().is_empty()
                {
                    texts.push(shared(
                        (EntryKey::Tool(tool.id.clone()), CardPart::Plan),
                        plan,
                    ));
                }
                let has_open_subagent = self.disclosed.iter().any(|(key, open)| {
                    *open && matches!(key, EntryKey::Subagent { tool: of, .. } if *of == tool.id)
                });
                if !has_open_subagent {
                    return texts;
                }
                let prepared = self
                    .tools
                    .prepare(None, ToolLook::of(thread.harness), tool, false);
                for PreparedSubagent {
                    subagent, output, ..
                } in prepared.subagents.iter()
                {
                    let card = EntryKey::Subagent {
                        tool: tool.id.clone(),
                        subagent: subagent.id.clone(),
                    };
                    if !self.is_expanded(&card, false) {
                        continue;
                    }
                    if !subagent.task.trim().is_empty() {
                        texts.push(shared((card.clone(), CardPart::Task), &subagent.task));
                    }
                    if let Some(output) = output {
                        texts.push(shared((card, CardPart::Reply), &output.full));
                    }
                }
            }
            Some(ThreadEntry::Subagent(session_id)) => {
                let card = EntryKey::ChildSession(session_id.clone());
                if let Some(child) = thread
                    .children
                    .get(session_id)
                    .filter(|_| self.is_expanded(&card, false))
                {
                    for (part, text) in [
                        (CardPart::Task, &child.task),
                        (CardPart::Reply, &child.answer),
                    ] {
                        if let Some(text) = text {
                            let key = (card.clone(), part);
                            let source =
                                changed(&key, text).then(|| SharedString::from(text.clone()));
                            texts.push((key, source));
                        }
                    }
                    for (place, entry) in child.entries.iter().enumerate() {
                        let (part, text) = match entry {
                            ChildEntry::Message(text) => (CardPart::Message(place), text),
                            ChildEntry::Thought(text) => (CardPart::Thought(place), text),
                            ChildEntry::Tool(_)
                            | ChildEntry::Child(_)
                            | ChildEntry::Received(_) => continue,
                        };
                        let key = (card.clone(), part);
                        let source = changed(&key, text).then(|| SharedString::from(text.clone()));
                        texts.push((key, source));
                    }
                }
            }
            Some(
                ThreadEntry::User { .. }
                | ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_),
            )
            | None => {}
        }
        texts
    }

    /// The Markdown in a row that is still being parsed.
    fn unparsed_texts_of(&self, row: usize, cx: &App) -> Vec<Entity<Markdown>> {
        let of_card = |is_shown: &dyn Fn(&EntryKey) -> bool| {
            self.card_texts
                .iter()
                .filter(|((card, _), _)| is_shown(card))
                .map(|(_, markdown)| markdown.clone())
                .collect::<Vec<_>>()
        };
        let mut texts = match self.thread.read(cx).shown_entries().get(row) {
            Some(ThreadEntry::Assistant { markdown, .. }) => vec![markdown.clone()],
            Some(ThreadEntry::Thought { .. }) => self
                .entry_key(row)
                .and_then(|key| self.thoughts.get(&key).cloned())
                .into_iter()
                .collect(),
            Some(ThreadEntry::Tool(tool)) => of_card(&|card| match card {
                EntryKey::Tool(id) | EntryKey::Subagent { tool: id, .. } => *id == tool.id,
                EntryKey::Thought { .. } | EntryKey::ChildSession(_) => false,
            }),
            Some(ThreadEntry::Subagent(session)) => of_card(&|card| match card {
                EntryKey::ChildSession(id) => id == session,
                EntryKey::Tool(_) | EntryKey::Thought { .. } | EntryKey::Subagent { .. } => false,
            }),
            Some(
                ThreadEntry::User { .. } | ThreadEntry::Notice { .. } | ThreadEntry::TurnEnd(_),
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
        MarkdownElement::new(markdown.clone(), style.clone())
            .on_url_click(move |url, window, cx| links::open(&url, &directory, window, cx))
    }

    pub(super) fn card_text(&self, card: EntryKey, part: CardPart, cx: &App) -> Option<AnyElement> {
        let report_copy_id = match &card {
            EntryKey::ChildSession(id) if part == CardPart::Reply => Some(format!("report-{id}")),
            EntryKey::ChildSession(_)
            | EntryKey::Tool(_)
            | EntryKey::Thought { .. }
            | EntryKey::Subagent { .. } => None,
        };
        let markdown = self.card_texts.get(&(card, part))?;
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
            return Some(text.into_any_element());
        }
        let copied = markdown.downgrade();
        Some(
            copyable(
                report_copy_id.unwrap_or_else(|| format!("card-text-{}", markdown.entity_id())),
                text,
                move |cx| {
                    copied
                        .read_with(cx, |markdown, _| markdown.source().to_string())
                        .unwrap_or_default()
                },
                cx,
            )
            .into_any_element(),
        )
    }

    /// Goes to the end of the transcript and stays there as it grows.
    pub(super) fn follow_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Whether the end of the transcript is out of sight because the user scrolled back. Rows
    /// below the screen may not have been measured yet, which also says that they are below it.
    pub(super) fn is_scrolled_back(&self) -> bool {
        if self.list.is_following_tail() {
            return false;
        }
        let viewport = self.list.viewport_bounds();
        let last_row = self.list.item_count().saturating_sub(1);
        if viewport.size.height <= px(0.) || self.list.logical_scroll_top().item_ix > last_row {
            return false;
        }
        let visible_bottom = viewport.bottom() - self.bottom_inset.get();
        self.list
            .bounds_for_item(last_row)
            .is_none_or(|bounds| bounds.bottom() > visible_bottom + px(1.))
    }

    /// Puts the top of `row` at the top of the screen.
    pub(super) fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.list.scroll_to(ListOffset {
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
        let height = self.list.viewport_bounds().size.height - self.bottom_inset.get();
        self.scroll_by(height * SCROLLED_PAGE_FRACTION * pages, cx);
    }

    fn scroll_by(&mut self, distance: Pixels, cx: &mut Context<Self>) {
        let offset = -self.list.scroll_px_offset_for_scrollbar().y;
        let end = self.list.max_offset_for_scrollbar().y;
        if distance > px(0.) && offset + distance >= end && self.all_rows_are_measured() {
            self.follow_end(cx);
        } else {
            self.list.scroll_by(distance);
            cx.notify();
        }
    }

    /// Whether the end of the transcript is known; rows far below the screen are not laid out.
    fn all_rows_are_measured(&self) -> bool {
        self.list
            .bounds_for_item(self.list.item_count().saturating_sub(1))
            .is_some()
    }

    /// Goes to the message before the screen's first line, or to the start of the one in sight.
    pub(super) fn scroll_to_previous_prompt(&mut self, cx: &mut Context<Self>) {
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
            || thread
                .shown_entries()
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::Thought { duration: None, .. }));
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
        let row = self.keys.iter().position(|row| match (row, key) {
            (Some(EntryKey::Tool(id)), EntryKey::Subagent { tool, .. }) => id == tool,
            (row, key) => row.as_ref() == Some(key),
        });
        if let Some(row) = row {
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
    fn is_thought_running(&self, index: usize, cx: &App) -> bool {
        matches!(
            self.thread.read(cx).shown_entries().get(index),
            Some(ThreadEntry::Thought { duration: None, .. })
        )
    }

    /// The key of the entry at `index`, when it can be opened.
    pub(crate) fn entry_key(&self, index: usize) -> Option<EntryKey> {
        self.keys.get(index)?.clone()
    }

    #[cfg(test)]
    pub(crate) fn toggle_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(key) = self.entry_key(index) {
            let is_open = self.is_entry_expanded(index, cx);
            self.toggle(&key, is_open, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_entry_expanded(&self, index: usize, cx: &App) -> bool {
        self.entry_key(index)
            .is_some_and(|key| self.is_expanded(&key, self.is_thought_running(index, cx)))
    }

    fn render_timeline_row(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let content = v_flex()
            .mx_auto()
            .w_full()
            .min_w_0()
            .max_w(px(TIMELINE_WIDTH))
            .px_4()
            .debug_selector(|| format!("timeline-row-content-{index}"))
            .map(|this| if index == 0 { this.pt_2() } else { this.pt_1() })
            .child(row);
        let timeline = cx.weak_entity();
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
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

    fn render_entry(
        &self,
        index: usize,
        entry: &ThreadEntry,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        match entry {
            ThreadEntry::User { text } => {
                let letters = keywords::keyword_letters(self.thread.read(cx).harness, text);
                ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .mt_3()
                    .px_3()
                    .py_2()
                    .agent_text(AgentText::Body, cx)
                    .text_color(colors.text)
                    .child(
                        StyledText::new(text.clone()).with_highlights(keyword_highlights(letters)),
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
                    .py_1()
                    .child(render_output(
                        format!("report-{index}"),
                        &PreparedOutput::new(text.clone().into(), MAX_SHOWN_LINES),
                        cx,
                    ))
                    .into_any_element()
            }
            ThreadEntry::Assistant { markdown, .. } => {
                let answer = self.agent_markdown(markdown, &self.markdown_style, cx);
                let copied = markdown.downgrade();
                copyable(
                    format!("answer-{}", markdown.entity_id()),
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .py_1()
                        .child(answer),
                    move |cx| {
                        copied
                            .read_with(cx, |markdown, _| markdown.source().to_string())
                            .unwrap_or_default()
                    },
                    cx,
                )
                .into_any_element()
            }
            ThreadEntry::Thought {
                text,
                started,
                duration,
            } => self.render_thought(index, text, *started, *duration, cx),
            ThreadEntry::Tool(tool) => self.render_tool(index, tool, window, cx),
            ThreadEntry::Subagent(session_id) => {
                self.render_child_session(index, session_id, window, cx)
            }
            ThreadEntry::TurnEnd(stats) => self
                .render_turn_footer(index, Some(stats), cx)
                .unwrap_or_else(|| gpui::Empty.into_any_element()),
            ThreadEntry::Notice { text, is_error } => h_flex()
                .group(SharedString::from(format!("notice-{index}")))
                .items_start()
                .w_full()
                .min_w_0()
                .gap_2()
                .py_1()
                .child(
                    div().flex_none().mt_0p5().child(
                        Icon::new(if *is_error {
                            IconName::XCircle
                        } else {
                            IconName::Info
                        })
                        .size(IconSize::Small)
                        .color(if *is_error {
                            Color::Error
                        } else {
                            Color::Muted
                        }),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .debug_selector(|| format!("notice-text-{index}"))
                        .child(Label::new(text.clone()).size(LabelSize::Small).color(
                            if *is_error {
                                Color::Error
                            } else {
                                Color::Muted
                            },
                        )),
                )
                .when(*is_error, |this| {
                    this.child(
                        named(
                            format!("copy-notice-{index}"),
                            copy_button(("copy-notice", index), text.clone()),
                        )
                        .visible_on_hover(SharedString::from(format!("notice-{index}"))),
                    )
                })
                .into_any_element(),
        }
    }

    /// A thought: a line that opens it, and while it is being written its last lines.
    fn render_thought(
        &self,
        index: usize,
        text: &str,
        started: Instant,
        duration: Option<Duration>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let running = duration.is_none();
        let key = self.entry_key(index);
        let opened_by_user = key
            .as_ref()
            .and_then(|key| self.disclosed.get(key).copied());
        let expanded = opened_by_user.unwrap_or(running);
        let is_preview = running && opened_by_user.is_none();
        let label: SharedString = match duration {
            Some(duration) if duration < SHORTEST_SHOWN_THOUGHT => "Thought".into(),
            Some(duration) => format!("Thought for {}", format_duration(duration)).into(),
            None => format!("Thinking… {}", format_duration(started.elapsed())).into(),
        };
        let icon = if running {
            self.pulses
                .icon(IconName::ToolThink, IconSize::Small, Color::Muted, cx)
                .into_any_element()
        } else {
            Icon::new(IconName::ToolThink)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element()
        };
        let body = expanded.then(|| {
            let parsed = key
                .as_ref()
                .and_then(|key| self.thoughts.get(key))
                .filter(|markdown| !markdown.read(cx).is_parsing());
            let thought = match parsed {
                Some(markdown) => {
                    let directory = self.thread.read(cx).directory.clone();
                    MarkdownElement::new(markdown.clone(), self.thought_style.clone())
                        .on_url_click(move |url, window, cx| {
                            links::open(&url, &directory, window, cx)
                        })
                        .into_any_element()
                }
                None => div()
                    .agent_text(AgentText::Body, cx)
                    .text_color(colors.text_muted)
                    .child(
                        if is_preview {
                            end_of_thought(text.trim())
                        } else {
                            text.trim()
                        }
                        .to_string(),
                    )
                    .into_any_element(),
            };
            div()
                .debug_selector(move || format!("thread-thought-body-{index}"))
                .relative()
                .w_full()
                .min_w_0()
                .ml(rems(0.4))
                .my_1()
                .pl_3p5()
                .border_l_1()
                .border_color(colors.border_variant)
                .when(is_preview, |this| {
                    // The end of the text stays in view, and what no longer fits leaves at
                    // the top.
                    this.flex()
                        .flex_col()
                        .justify_end()
                        .max_h(THOUGHT_PREVIEW_HEIGHT)
                        .overflow_hidden()
                })
                .child(div().flex_none().w_full().min_w_0().child(thought))
        });
        v_flex()
            .w_full()
            .min_w_0()
            .child(
                h_flex()
                    .id(SharedString::from(format!("thread-thought-{index}")))
                    .debug_selector(move || format!("thread-thought-{index}"))
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .py_1()
                    .rounded(GLASS_RADIUS_SMALL)
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.ghost_element_hover))
                    .child(icon)
                    .child(
                        Label::new(label)
                            .size(LabelSize::Default)
                            .color(Color::Muted),
                    )
                    .child(div().flex_1())
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(key) = &key {
                            this.toggle(key, expanded, cx);
                        }
                    })),
            )
            .children(body)
            .into_any_element()
    }

    pub(super) fn render_subagent(
        &self,
        index: usize,
        tool: &SharedString,
        prepared: &PreparedSubagent,
        cx: &Context<Self>,
    ) -> AnyElement {
        let PreparedSubagent {
            subagent,
            output,
            task_preview,
        } = prepared;
        let key = EntryKey::Subagent {
            tool: tool.clone(),
            subagent: subagent.id.clone(),
        };
        let expanded = self.is_expanded(&key, false);
        let output_id = format!("subagent-output-{tool}-{}", subagent.id);
        let running = matches!(
            subagent.status,
            SubagentStatus::Running | SubagentStatus::Pending
        );
        let (icon, icon_color) = match subagent.status {
            SubagentStatus::Pending => (IconName::Circle, Color::Muted),
            SubagentStatus::Running => (IconName::ArrowCircle, Color::Accent),
            SubagentStatus::Completed => (IconName::Check, Color::Success),
            SubagentStatus::Failed => (IconName::XCircle, Color::Error),
            SubagentStatus::Aborted => (IconName::Dash, Color::Muted),
        };
        let element_id = SharedString::from(format!("subagent-{tool}-{}", subagent.id));
        let icon = if running {
            self.pulses
                .icon(icon, IconSize::Small, icon_color, cx)
                .into_any_element()
        } else {
            div()
                .flex_none()
                .child(Icon::new(icon).size(IconSize::Small).color(icon_color))
                .into_any_element()
        };
        let stats = subagent_stats(subagent);
        // The model id without its provider, as omp's badge shows it.
        let model_badge = subagent.model.as_ref().map(|model| {
            SharedString::from(
                model
                    .rsplit_once('/')
                    .map(|(_, id)| id)
                    .unwrap_or(model)
                    .to_string(),
            )
        });
        let primary_name = if subagent.id.trim().is_empty() {
            subagent.agent.clone()
        } else {
            subagent.id.clone()
        };
        let role_badge = (!subagent.agent.trim().is_empty()
            && !primary_name.eq_ignore_ascii_case(&subagent.agent))
        .then(|| subagent.agent.clone());
        let has_task = !subagent.task.trim().is_empty();
        let shown_preview = (has_task && !expanded).then(|| task_preview.clone());
        let task_selector = format!("thread-subagent-task-{index}-{}", subagent.id);
        let preview_selector = format!("thread-subagent-preview-{index}-{}", subagent.id);
        let output_selector = format!("thread-subagent-output-{index}-{}", subagent.id);
        let activity = subagent.activity.clone();
        let body = expanded.then(|| {
            v_flex()
                .pl(px(24.))
                .pb_1()
                .gap_2()
                .w_full()
                .min_w_0()
                .when_some(
                    self.card_text(key.clone(), CardPart::Task, cx),
                    |this, task| {
                        this.child(
                            v_flex()
                                .gap_0p5()
                                .min_w_0()
                                .debug_selector(move || task_selector)
                                .child(
                                    Label::new("Task")
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                )
                                .child(task),
                        )
                    },
                )
                .when_some(
                    activity
                        .clone()
                        .filter(|activity| !activity.trim().is_empty()),
                    |this, activity| {
                        this.child(
                            Label::new(activity)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                    },
                )
                .when_some(subagent_model_line(subagent), |this, model| {
                    this.child(Label::new(model).size(LabelSize::Small).color(
                        if subagent.model_is_fallback {
                            Color::Warning
                        } else {
                            Color::Placeholder
                        },
                    ))
                })
                .when(!subagent.recent_tools.is_empty(), |this| {
                    this.child(v_flex().gap_0p5().w_full().min_w_0().children(
                        render_subagent_tool_rows(index, &subagent.id, &subagent.recent_tools),
                    ))
                })
                .when_some(
                    self.card_text(key.clone(), CardPart::Reply, cx),
                    |this, reply| {
                        this.child(
                            div()
                                .min_w_0()
                                .debug_selector(move || output_selector)
                                .child(reply),
                        )
                    },
                )
        });
        let collapsed_recent =
            (!expanded && running && !subagent.recent_tools.is_empty()).then(|| {
                v_flex()
                    .pl(px(24.))
                    .pb_1()
                    .gap_0p5()
                    .w_full()
                    .min_w_0()
                    .children(render_subagent_tool_rows(
                        index,
                        &subagent.id,
                        &subagent.recent_tools,
                    ))
            });
        let collapsed_output = output
            .as_ref()
            .filter(|_| !expanded && subagent.status == SubagentStatus::Failed)
            .map(|output| render_output(output_id.clone(), output, cx));
        let name_selector = format!("thread-subagent-name-{index}-{}", subagent.id);
        let role_selector = format!("thread-subagent-role-{index}-{}", subagent.id);
        let model_selector = format!("thread-subagent-model-{index}-{}", subagent.id);
        let stats_selector = format!("thread-subagent-stats-{index}-{}", subagent.id);
        let header_selector = format!("thread-subagent-header-{index}-{}", subagent.id);
        let card_selector = format!("thread-subagent-{index}-{}", subagent.id);
        let has_stats = !stats.is_empty();
        ui::flat_card(GLASS_RADIUS_MEDIUM, cx)
            .v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .debug_selector(move || card_selector)
            .px_2()
            .py_1p5()
            .child(
                v_flex()
                    .id(element_id)
                    .debug_selector(move || header_selector)
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(icon)
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .flex_wrap()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .debug_selector(move || name_selector)
                                            .child(
                                                Label::new(primary_name)
                                                    .size(LabelSize::Default)
                                                    .weight(FontWeight::SEMIBOLD)
                                                    .truncate(),
                                            ),
                                    )
                                    .when_some(role_badge, |this, role| {
                                        this.child(
                                            div()
                                                .min_w_0()
                                                .debug_selector(move || role_selector)
                                                .child(
                                                    Label::new(role)
                                                        .size(LabelSize::Small)
                                                        .color(Color::Accent)
                                                        .truncate(),
                                                ),
                                        )
                                    })
                                    .when_some(model_badge, |this, badge| {
                                        this.child(
                                            div()
                                                .min_w_0()
                                                .debug_selector(move || model_selector)
                                                .child(
                                                    Label::new(badge)
                                                        .size(LabelSize::Small)
                                                        .color(if subagent.model_is_fallback {
                                                            Color::Warning
                                                        } else {
                                                            Color::Accent
                                                        })
                                                        .truncate(),
                                                ),
                                        )
                                    }),
                            )
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(IconSize::Small)
                                .color(Color::Placeholder),
                            ),
                    )
                    .when(shown_preview.is_some() || has_stats, |this| {
                        this.child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .flex_wrap()
                                .justify_between()
                                .gap_1()
                                .items_center()
                                .when_some(shown_preview, |this, preview| {
                                    this.child(
                                        div()
                                            .min_w_0()
                                            .debug_selector(move || preview_selector)
                                            .child(
                                                Label::new(preview)
                                                    .size(LabelSize::Small)
                                                    .color(Color::Muted)
                                                    .truncate(),
                                            ),
                                    )
                                })
                                .when(has_stats, |this| {
                                    this.child(
                                        div()
                                            .min_w_0()
                                            .debug_selector(move || stats_selector)
                                            .child(
                                                Label::new(stats)
                                                    .size(LabelSize::Small)
                                                    .color(Color::Placeholder)
                                                    .truncate(),
                                            ),
                                    )
                                }),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, expanded, cx))),
            )
            .children(body)
            .children(collapsed_recent)
            .children(collapsed_output)
            .into_any_element()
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
                    .py_2()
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
            .py_2()
            .child(
                Label::new(format!("Starting {}…", harness.name()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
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
        self.pulses.clear();
        self.permission_prompts.read(cx).forget_places();
        let text_metrics = TextMetrics::current(window, cx);
        let text_size_changed = self
            .text_metrics
            .is_some_and(|previous| previous != text_metrics);
        self.text_metrics = Some(text_metrics);
        if text_size_changed {
            self.list.remeasure();
        }
        self.markdown_style = markdown_style(AgentText::Body, window, cx);
        self.thought_style = thought_style(window, cx);
        self.task_style = task_style(window, cx);
        div()
            .id("thread-timeline")
            .debug_selector(|| "thread-timeline".into())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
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
            .child(
                // Ends above the composer, which floats over the transcript.
                div()
                    .id("thread-scrollbar")
                    .debug_selector(|| "thread-scrollbar".into())
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom(self.bottom_inset.get())
                    .w(SCROLLBAR_WIDTH)
                    .vertical_scrollbar_for(
                        &TimelineScroll {
                            list: self.list.clone(),
                            bottom_inset: self.bottom_inset.clone(),
                        },
                        window,
                        cx,
                    ),
            )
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
        .color(Color::Muted)
        .into_any_element()
}

pub(super) fn activity_line(
    id: impl Into<ElementId>,
    icon: AnyElement,
    label: SharedString,
    trailing: Option<AnyElement>,
    expanded: Option<bool>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .w_full()
        .min_w_0()
        .py_1()
        .gap_2()
        .rounded(GLASS_RADIUS_SMALL)
        .when(expanded.is_some(), |this| {
            this.cursor_pointer().on_click(on_click)
        })
        .child(icon)
        .child(
            Label::new(label)
                .size(LabelSize::Default)
                .color(Color::Default)
                .flex_1()
                .truncate(),
        )
        .children(trailing)
        .children(expanded.map(|expanded| {
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::XSmall)
            .color(Color::Placeholder)
        }))
}

fn render_subagent_tool_rows(
    index: usize,
    id: &SharedString,
    tools: &[SharedString],
) -> Vec<AnyElement> {
    tools
        .iter()
        .enumerate()
        .map(|(tool_index, tool)| {
            let selector = format!("thread-subagent-tool-{index}-{id}-{tool_index}");
            h_flex()
                .debug_selector(move || selector)
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    Icon::new(IconName::ToolHammer)
                        .size(IconSize::Small)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(tool.clone())
                        .flex_1()
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .into_any_element()
        })
        .collect()
}

/// The last lines of `text`, so that a thought costs as much to draw however long it got.
fn end_of_thought(text: &str) -> &str {
    let cut = text.len().saturating_sub(THOUGHT_PREVIEW_BYTES) / THOUGHT_PREVIEW_STEP
        * THOUGHT_PREVIEW_STEP;
    if cut == 0 {
        return text;
    }
    let (_, end) = text.split_at(text.ceil_char_boundary(cut));
    let line_end = end
        .find('\n')
        .filter(|line_end| *line_end < THOUGHT_PREVIEW_STEP);
    match line_end.or_else(|| end.find(' ')) {
        Some(separator) => end.split_at(separator + 1).1,
        None => end,
    }
}

/// Thoughts read as an aside: smaller and paler than an answer.
fn thought_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Body, window, cx);
    style.base_text_style.color = cx.theme().colors().text_muted;
    style
}

fn task_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = markdown_style(AgentText::Body, window, cx);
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
            level.font_size = Some(AgentText::Body.size(cx).into());
            level.line_height = Some(AgentText::Body.line_height(cx));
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
    fn a_long_thought_is_drawn_from_a_line_near_its_end() {
        assert_eq!(end_of_thought("short"), "short");
        let line = "a line of the thought\n";
        let long = line.repeat(10_000);
        let end = end_of_thought(&long);
        assert!((THOUGHT_PREVIEW_BYTES / 2..2 * THOUGHT_PREVIEW_BYTES).contains(&end.len()));
        assert!(end.starts_with(line) && long.ends_with(end));
        let grown = format!("{long}{line}");
        assert_eq!(
            end_of_thought(&grown).len(),
            end.len() + line.len(),
            "the first line stays where it is while a little is added"
        );
        let without_lines = "é".repeat(THOUGHT_PREVIEW_BYTES);
        assert!(without_lines.ends_with(end_of_thought(&without_lines)));
    }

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
