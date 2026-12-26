#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 1780 lines")
)]
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FollowMode, FontWeight, ListAlignment,
    ListState, SharedString, Subscription, Task, Window, list, px,
};
use markdown::Markdown;
use theme::ActiveTheme as _;
use ui::{ContextMenu, GLASS_RADIUS_SMALL, Tooltip, prelude::*, right_click_menu};

use super::{
    format::{format_duration, subagent_model_line, subagent_stats, thought_preview},
    named,
    timeline::{
        CardPart, EntryKey, TIMELINE_OVERDRAW, Timeline, TimelineEvent, activity_line, on_rail,
        tool_detail,
    },
    tool_body::{ToolLook, render_sections},
};
use crate::{
    StopTurn, design,
    thread::{
        AgentThread, Subagent, SubagentStatus, ThreadEntry, ToolEntry,
        child_sessions::{ChildEntry, ChildSession, ChildState},
        omp::subagent_transcript::{SubagentTranscript, TranscriptFile, TranscriptRead},
    },
};

const TRANSCRIPT_POLL: Duration = Duration::from_secs(1);
pub(super) const TASK_ROW: usize = 0;
const ROWS_BESIDE_ENTRIES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SubagentState {
    Pending,
    Running,
    NeedsInput,
    Completed,
    Failed,
    Stopped,
}

impl SubagentState {
    pub(super) fn of_subagent(status: SubagentStatus) -> Self {
        match status {
            SubagentStatus::Pending => Self::Pending,
            SubagentStatus::Running => Self::Running,
            SubagentStatus::Completed => Self::Completed,
            SubagentStatus::Failed => Self::Failed,
            SubagentStatus::Aborted => Self::Stopped,
        }
    }

    fn of_child(thread: &AgentThread, child: &ChildSession) -> Self {
        let waits_for_answer =
            || {
                thread.permissions.iter().any(|permission| {
                    permission.child_session.as_deref() == Some(child.id.as_ref())
                }) || thread
                    .elicitations
                    .iter()
                    .any(|elicitation| elicitation.session_id.as_deref() == Some(child.id.as_ref()))
            };
        if child.failed() {
            Self::Failed
        } else if child.is_running() {
            if child.state == ChildState::NeedsInput || waits_for_answer() {
                Self::NeedsInput
            } else {
                Self::Running
            }
        } else if child.cancelled() || child.state == ChildState::Unknown {
            Self::Stopped
        } else {
            Self::Completed
        }
    }

    pub(super) fn is_running(self) -> bool {
        match self {
            Self::Pending | Self::Running | Self::NeedsInput => true,
            Self::Completed | Self::Failed | Self::Stopped => false,
        }
    }

    pub(super) fn icon(self) -> (IconName, Color) {
        match self {
            Self::Pending => (IconName::Circle, Color::Muted),
            Self::Running => (IconName::ArrowCircle, Color::Accent),
            Self::NeedsInput => (IconName::Warning, Color::Warning),
            Self::Completed => (IconName::Check, Color::Success),
            Self::Failed => (IconName::XCircle, Color::Error),
            Self::Stopped => (IconName::Dash, Color::Muted),
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct SubagentClocks(Rc<RefCell<HashMap<EntryKey, Instant>>>);

impl SubagentClocks {
    pub(super) fn running_for(&self, key: &EntryKey, now: Instant) -> Duration {
        let since = *self.0.borrow_mut().entry(key.clone()).or_insert(now);
        now.saturating_duration_since(since)
    }

    fn time_of(&self, key: &EntryKey, subagent: &Subagent, now: Instant) -> Option<Duration> {
        subagent.duration.or_else(|| {
            (subagent.status == SubagentStatus::Running)
                .then(|| self.running_for(key, now))
                .filter(|running_for| running_for.as_secs() > 0)
        })
    }
}

pub(super) fn subagent_name(subagent: &Subagent) -> SharedString {
    if subagent.id.trim().is_empty() {
        subagent.agent.clone()
    } else {
        subagent.id.clone()
    }
}

fn subagent_role(subagent: &Subagent) -> Option<SharedString> {
    (!subagent.agent.trim().is_empty()
        && !subagent_name(subagent).eq_ignore_ascii_case(&subagent.agent))
    .then(|| subagent.agent.clone())
}

/// The model id without its provider, as omp's badge shows it.
fn model_badge(subagent: &Subagent) -> Option<SharedString> {
    subagent.model.as_ref().map(|model| {
        model
            .rsplit_once('/')
            .map_or_else(|| model.clone(), |(_, id)| id.to_string().into())
    })
}

fn child_role(child: &ChildSession) -> Option<SharedString> {
    child
        .description
        .clone()
        .filter(|role| Some(role) != child.title.as_ref() && *role != child.label())
}

/// What omp's line under the header says, as far as the agent tells.
fn child_model_line(child: &ChildSession) -> Option<String> {
    let effort = child.effort.as_ref()?;
    Some(match &child.model {
        Some(model) => format!("{model} · thinking {effort}"),
        None => format!("thinking {effort}"),
    })
}

fn child_time(child: &ChildSession, now: Instant) -> Option<Duration> {
    child.duration.or_else(|| {
        child
            .timed
            .then(|| now.saturating_duration_since(child.started))
    })
}

fn family<'a>(thread: &'a AgentThread, id: &str) -> Vec<(usize, &'a ChildSession)> {
    fn gather<'a>(
        thread: &'a AgentThread,
        id: &str,
        depth: usize,
        found: &mut Vec<(usize, &'a ChildSession)>,
    ) {
        let Some(child) = thread.children.get(id) else {
            return;
        };
        if found.iter().any(|(_, seen)| seen.id == child.id) {
            return;
        }
        found.push((depth, child));
        for entry in &child.entries {
            if let ChildEntry::Child(id) = entry {
                gather(thread, id, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    gather(thread, id, 0, &mut found);
    found
}

pub(super) struct ListedSubagent {
    pub(super) key: EntryKey,
    pub(super) id: SharedString,
    pub(super) depth: usize,
    pub(super) state: SubagentState,
    pub(super) name: SharedString,
    pub(super) role: Option<SharedString>,
    pub(super) model: Option<SharedString>,
    pub(super) doing: Option<SharedString>,
    pub(super) numbers: String,
}

fn numbers(tool_count: u64, time: Option<Duration>) -> String {
    let tools = match tool_count {
        0 => None,
        1 => Some("1 tool".to_string()),
        count => Some(format!("{count} tools")),
    };
    tools
        .into_iter()
        .chain(time.map(format_duration))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn holds_running_subagent(thread: &AgentThread, entry: &ThreadEntry) -> bool {
    match entry {
        ThreadEntry::Tool(tool) => tool
            .reading(ToolEntry::subagents)
            .iter()
            .any(|subagent| SubagentState::of_subagent(subagent.status).is_running()),
        ThreadEntry::Subagent(id) => family(thread, id)
            .iter()
            .any(|(_, child)| child.is_running()),
        ThreadEntry::User { .. }
        | ThreadEntry::Assistant { .. }
        | ThreadEntry::Thought { .. }
        | ThreadEntry::Notice { .. }
        | ThreadEntry::TurnEnd(_) => false,
    }
}

pub(super) fn listed_subagents(
    thread: &AgentThread,
    clocks: &SubagentClocks,
    now: Instant,
) -> Vec<ListedSubagent> {
    let rows = thread.rows_with_subagents();
    if rows.is_empty() {
        return Vec::new();
    }
    let entries = thread.shown_entries();
    let is_message = |entry: &ThreadEntry| matches!(entry, ThreadEntry::User { .. });
    let last_message = entries.iter().rposition(is_message);
    let first_running = rows.iter().copied().find(|row| {
        entries
            .get(*row)
            .is_some_and(|entry| holds_running_subagent(thread, entry))
    });
    let start = match first_running.zip(last_message) {
        Some((running, message)) if running < message => entries
            .get(..running)
            .and_then(|before| before.iter().rposition(is_message)),
        Some(_) | None => last_message,
    }
    .unwrap_or(0);
    let mut listed = Vec::new();
    for entry in rows
        .into_iter()
        .filter(|row| *row >= start)
        .filter_map(|row| entries.get(row))
    {
        match entry {
            ThreadEntry::Tool(tool) => {
                for subagent in tool.reading(ToolEntry::subagents).iter() {
                    let key = EntryKey::Subagent {
                        tool: tool.id.clone(),
                        subagent: subagent.id.clone(),
                    };
                    let state = SubagentState::of_subagent(subagent.status);
                    let time = clocks.time_of(&key, subagent, now);
                    listed.push(ListedSubagent {
                        key,
                        id: subagent.id.clone(),
                        depth: 0,
                        state,
                        name: subagent_name(subagent),
                        role: subagent_role(subagent),
                        model: model_badge(subagent),
                        doing: state
                            .is_running()
                            .then(|| {
                                subagent
                                    .activity
                                    .clone()
                                    .or_else(|| subagent.recent_tools.first().cloned())
                            })
                            .flatten(),
                        numbers: numbers(subagent.tool_count, time),
                    });
                }
            }
            ThreadEntry::Subagent(id) => {
                for (depth, child) in family(thread, id) {
                    let state = SubagentState::of_child(thread, child);
                    listed.push(ListedSubagent {
                        key: EntryKey::ChildSession(child.id.clone()),
                        id: child.id.clone(),
                        depth,
                        state,
                        name: child.label(),
                        role: child_role(child),
                        model: child.model.clone(),
                        doing: state
                            .is_running()
                            .then(|| {
                                child.tools().last().map(|tool| {
                                    SharedString::clone(&tool.reading(super::format::tool_label))
                                })
                            })
                            .flatten(),
                        numbers: numbers(child.tool_count() as u64, child_time(child, now)),
                    });
                }
            }
            ThreadEntry::User { .. }
            | ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_) => {}
        }
    }
    listed
}

enum Subject<'a> {
    Child(&'a ChildSession),
    Task {
        subagents: Rc<Vec<Subagent>>,
        index: usize,
    },
}

impl<'a> Subject<'a> {
    fn find(thread: &'a AgentThread, key: &EntryKey) -> Option<Self> {
        match key {
            EntryKey::ChildSession(id) => thread.children.get(id).map(Self::Child),
            EntryKey::Subagent { tool, subagent } => {
                let tool = match thread.stored_tail() {
                    Some(tail) => tail
                        .iter()
                        .filter_map(|entry| {
                            if let ThreadEntry::Tool(tool) = entry {
                                Some(tool)
                            } else {
                                None
                            }
                        })
                        .find(|entry| entry.id == *tool),
                    None => thread.tool(tool),
                }?;
                let subagents = tool.reading(ToolEntry::subagents);
                let index = subagents.iter().position(|found| found.id == *subagent)?;
                Some(Self::Task { subagents, index })
            }
            EntryKey::Tool(_)
            | EntryKey::Thought { .. }
            | EntryKey::User { .. }
            | EntryKey::Notice { .. }
            | EntryKey::Steps(_) => None,
        }
    }

    fn subagent(&self) -> Option<&Subagent> {
        match self {
            Self::Child(_) => None,
            Self::Task { subagents, index } => subagents.get(*index),
        }
    }

    fn state(&self, thread: &AgentThread) -> SubagentState {
        match self {
            Self::Child(child) => SubagentState::of_child(thread, child),
            Self::Task { .. } => self.subagent().map_or(SubagentState::Stopped, |subagent| {
                SubagentState::of_subagent(subagent.status)
            }),
        }
    }

    fn entries<'b>(&'b self, transcript: &'b SubagentTranscript) -> &'b [ChildEntry] {
        match self {
            Self::Child(child) => &child.entries,
            Self::Task { .. } => &transcript.entries,
        }
    }

    fn task<'b>(&'b self, transcript: &'b SubagentTranscript) -> Option<&'b str> {
        match self {
            Self::Child(child) => child.task.as_deref(),
            Self::Task { .. } => self
                .subagent()
                .map(|subagent| &*subagent.task)
                .filter(|task| !task.trim().is_empty())
                .or(transcript.prompt.as_deref()),
        }
    }

    fn report(&self, transcript: &SubagentTranscript) -> Option<&str> {
        match self {
            Self::Child(child) => child.answer.as_deref(),
            Self::Task { .. } => self
                .subagent()
                .filter(|subagent| {
                    transcript.entries.is_empty()
                        || !SubagentState::of_subagent(subagent.status).is_running()
                })
                .and_then(|subagent| subagent.output.as_deref())
                .filter(|output| !output.trim().is_empty()),
        }
    }
}

pub(super) struct OpenedText {
    pub(super) markdown: Entity<Markdown>,
    _parsed: Subscription,
}

pub(super) struct OpenedSubagent {
    pub(super) key: EntryKey,
    pub(super) list: ListState,
    pub(super) entry_count: usize,
    pub(super) texts: HashMap<CardPart, OpenedText>,
    transcript: SubagentTranscript,
    read_error: Option<SharedString>,
    _read: Task<()>,
}

/// `Done (12 tool uses · 45s)`, Claude Code's line for a finished subagent.
pub(crate) fn child_summary(child: &ChildSession, elapsed: Duration) -> String {
    let tools = match child.tool_count() {
        1 => "1 tool use".to_string(),
        count => format!("{count} tool uses"),
    };
    let duration = child
        .duration
        .or(child.timed.then_some(elapsed))
        .map(|duration| format!(" · {}", format_duration(duration)))
        .unwrap_or_default();
    let verb = if child.failed() {
        "Failed"
    } else if child.cancelled() {
        "Stopped"
    } else if child.state == ChildState::Unknown {
        "Interrupted"
    } else if child.is_running() {
        "Working"
    } else {
        "Done"
    };
    format!("{verb} ({tools}{duration})")
}

impl Timeline {
    fn state_icon(&self, state: SubagentState, cx: &Context<Self>) -> AnyElement {
        let (icon, color) = state.icon();
        match state {
            SubagentState::Running => self
                .pulses
                .icon(icon, IconSize::Small, color, cx)
                .into_any_element(),
            SubagentState::Pending
            | SubagentState::NeedsInput
            | SubagentState::Completed
            | SubagentState::Failed
            | SubagentState::Stopped => div()
                .flex_none()
                .child(Icon::new(icon).size(IconSize::Small).color(color))
                .into_any_element(),
        }
    }

    pub(super) fn render_child_session(
        &self,
        index: usize,
        session_id: &SharedString,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let Some(child) = thread.children.get(session_id) else {
            return div().into_any_element();
        };
        let key = EntryKey::ChildSession(child.id.clone());
        let now = cx.background_executor().now();
        let summary = child_summary(child, now.saturating_duration_since(child.started));
        let selector = format!("thread-child-{index}-{}", child.id);
        h_flex()
            .id(SharedString::from(format!("subagent-line-{}", child.id)))
            .debug_selector(move || selector)
            .w_full()
            .min_w_0()
            .gap_2()
            .rounded(GLASS_RADIUS_SMALL)
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .child(self.state_icon(SubagentState::of_child(thread, child), cx))
            .child(
                div().min_w_0().child(
                    Label::new(child.label())
                        .size(LabelSize::Default)
                        .truncate(),
                ),
            )
            .when_some(child_role(child), |this, role| {
                this.child(
                    div().min_w_0().child(
                        Label::new(role)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
            })
            .child(div().flex_1())
            .child(tool_detail(summary.into()))
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(IconSize::Small)
                    .color(Color::Placeholder),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_subagent(key.clone(), window, cx)),
            )
            .into_any_element()
    }

    pub(super) fn opened_subagent_is_running(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        self.opened
            .as_ref()
            .and_then(|opened| Subject::find(thread, &opened.key))
            .is_some_and(|subject| subject.state(thread).is_running())
    }

    pub(super) fn toggle_subagent(
        &mut self,
        key: EntryKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opened.as_ref().is_some_and(|opened| opened.key == key) {
            self.close_subagent(cx);
        } else {
            self.open_subagent(key, window, cx);
        }
    }

    pub(super) fn open_subagent(
        &mut self,
        key: EntryKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (is_running, file) = {
            let thread = self.thread.read(cx);
            let Some(subject) = Subject::find(thread, &key) else {
                return;
            };
            let file = match &key {
                EntryKey::Subagent { subagent, .. } => thread.omp_transcript_file(subagent),
                EntryKey::ChildSession(_)
                | EntryKey::Tool(_)
                | EntryKey::Thought { .. }
                | EntryKey::User { .. }
                | EntryKey::Notice { .. }
                | EntryKey::Steps(_) => None,
            };
            (subject.state(thread).is_running(), file)
        };
        let list = ListState::new(
            ROWS_BESIDE_ENTRIES,
            ListAlignment::Top,
            px(TIMELINE_OVERDRAW),
        );
        if is_running {
            list.set_follow_mode(FollowMode::Tail);
        }
        let read = match file {
            Some(file) => self.read_transcript(file, cx),
            None => Task::ready(()),
        };
        self.opened = Some(OpenedSubagent {
            key: key.clone(),
            list,
            entry_count: 0,
            texts: HashMap::default(),
            transcript: SubagentTranscript::default(),
            read_error: None,
            _read: read,
        });
        self.sync_opened_subagent(cx);
        window.focus(&self.subagent_focus, cx);
        cx.emit(TimelineEvent::OpenedSubagent(Some(key)));
        cx.notify();
    }

    pub(super) fn close_subagent(&mut self, cx: &mut Context<Self>) {
        if self.opened.take().is_some() {
            cx.emit(TimelineEvent::OpenedSubagent(None));
            cx.notify();
        }
    }

    fn read_transcript(&self, file: TranscriptFile, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut file = file;
            loop {
                let Ok(is_running) =
                    this.read_with(cx, |this, cx| this.opened_subagent_is_running(cx))
                else {
                    return;
                };
                let (returned, read) = cx
                    .background_spawn(async move {
                        let read = file.read_appended().await;
                        (file, read)
                    })
                    .await;
                file = returned;
                if this
                    .update(cx, |this, cx| this.apply_transcript(read, cx))
                    .is_err()
                    || !is_running
                {
                    return;
                }
                cx.background_executor().timer(TRANSCRIPT_POLL).await;
            }
        })
    }

    fn apply_transcript(
        &mut self,
        read: anyhow::Result<Option<TranscriptRead>>,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        match read {
            Ok(Some(read)) => {
                opened.read_error = None;
                opened.transcript.apply(read);
            }
            Ok(None) => return,
            Err(error) => {
                log::error!("reading a subagent's transcript: {error:#}");
                opened.read_error =
                    Some(format!("Could not read what this subagent did: {error}").into());
            }
        }
        self.sync_opened_subagent(cx);
        cx.notify();
    }

    pub(super) fn sync_opened_subagent(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = &self.opened else {
            return;
        };
        let thread = self.thread.read(cx);
        let Some(subject) = Subject::find(thread, &opened.key) else {
            self.close_subagent(cx);
            return;
        };
        let entries = subject.entries(&opened.transcript);
        let entry_count = entries.len();
        let changed = |part: CardPart, text: &str| {
            opened
                .texts
                .get(&part)
                .is_none_or(|shown| shown.markdown.read(cx).source().as_ref() != text)
                .then(|| (part, SharedString::from(text.to_string())))
        };
        let texts = subject
            .task(&opened.transcript)
            .and_then(|task| changed(CardPart::Task, task))
            .into_iter()
            .chain(
                subject
                    .report(&opened.transcript)
                    .and_then(|report| changed(CardPart::Reply, report)),
            )
            .chain(
                entries
                    .iter()
                    .enumerate()
                    .filter_map(|(place, entry)| match entry {
                        ChildEntry::Message(text) => changed(CardPart::Message(place), text),
                        ChildEntry::Thought(text) => changed(CardPart::Thought(place), text),
                        ChildEntry::Tool(_) | ChildEntry::Child(_) | ChildEntry::Received(_) => {
                            None
                        }
                    }),
            )
            .collect::<Vec<_>>();
        let Some(opened) = &mut self.opened else {
            return;
        };
        for (part, text) in texts {
            match opened.texts.get(&part) {
                Some(shown) => shown
                    .markdown
                    .update(cx, |markdown, cx| markdown.replace(text, cx)),
                None => {
                    let markdown = cx.new(|cx| Markdown::new(text, None, None, cx));
                    let parsed = cx.observe(&markdown, |this, _, cx| {
                        if let Some(opened) = &this.opened {
                            opened.list.remeasure_items(0..opened.list.item_count());
                        }
                        cx.emit(TimelineEvent::TextsChanged);
                        cx.notify();
                    });
                    opened.texts.insert(
                        part,
                        OpenedText {
                            markdown,
                            _parsed: parsed,
                        },
                    );
                }
            }
        }
        let shown_count = opened.entry_count;
        let first_entry_row = TASK_ROW + 1;
        if entry_count > shown_count {
            let end = first_entry_row + shown_count;
            opened.list.splice(end..end, entry_count - shown_count);
        } else if entry_count < shown_count {
            opened.list.splice(
                first_entry_row + entry_count..first_entry_row + shown_count,
                0,
            );
        }
        opened.entry_count = entry_count;
        opened.list.remeasure_items(0..opened.list.item_count());
        cx.emit(TimelineEvent::TextsChanged);
    }

    pub(super) fn render_opened_subagent(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let opened = self.opened.as_ref()?;
        let list_state = opened.list.clone();
        let header = self.render_subagent_header(opened, cx)?;
        let scrollbar = self.render_scrollbar("subagent-scrollbar", list_state.clone(), window, cx);
        Some(
            v_flex()
                .id("subagent-view")
                .debug_selector(|| "subagent-view".into())
                .key_context("AgentSubagent")
                .track_focus(&self.subagent_focus)
                .on_action(cx.listener(|this, _: &StopTurn, _, cx| this.close_subagent(cx)))
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(header)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .w_full()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            list(
                                list_state,
                                cx.processor(|this, row, window, cx| {
                                    this.render_subagent_row(row, window, cx)
                                }),
                            )
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .pb(self.bottom_inset.get()),
                        )
                        .child(scrollbar),
                )
                .into_any_element(),
        )
    }

    fn render_subagent_header(
        &self,
        opened: &OpenedSubagent,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let subject = Subject::find(thread, &opened.key)?;
        let now = cx.background_executor().now();
        let state = subject.state(thread);
        let (name, role, model, numbers, model_line, is_fallback, stop) = match &subject {
            Subject::Child(child) => {
                let stop = (child.is_running() && child.can_cancel).then(|| {
                    let weak_thread = self.thread.downgrade();
                    let child_id = child.id.clone();
                    named(
                        format!("stop-subagent-{child_id}"),
                        IconButton::new(
                            SharedString::from(format!("stop-subagent-{child_id}")),
                            IconName::Stop,
                        )
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Error)
                        .aria_label("Stop this subagent")
                        .tooltip(Tooltip::text("Stop this subagent"))
                        .on_click(move |_, _, cx| {
                            weak_thread
                                .update(cx, |thread, cx| thread.cancel_child(&child_id, cx))
                                .ok();
                        }),
                    )
                });
                (
                    child.label(),
                    child_role(child),
                    child.model.clone(),
                    child_summary(child, now.saturating_duration_since(child.started)),
                    child_model_line(child),
                    false,
                    stop,
                )
            }
            Subject::Task { .. } => {
                let subagent = subject.subagent()?;
                let mut timed = subagent.clone();
                timed.duration = self.clocks.time_of(&opened.key, subagent, now);
                (
                    subagent_name(subagent),
                    subagent_role(subagent),
                    model_badge(subagent),
                    subagent_stats(&timed),
                    subagent_model_line(subagent),
                    subagent.model_is_fallback,
                    None,
                )
            }
        };
        let part = |selector: &'static str, text: SharedString, color: Color| {
            div()
                .min_w_0()
                .debug_selector(move || selector.into())
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .color(color)
                        .truncate(),
                )
        };
        let back = named(
            "subagent-back",
            IconButton::new("subagent-back", IconName::ArrowLeft)
                .icon_size(IconSize::Small)
                .aria_label("Back")
                .tooltip(Tooltip::text("Back to the conversation"))
                .on_click(cx.listener(|this, _, _, cx| this.close_subagent(cx))),
        );
        Some(
            div()
                .flex_none()
                .w_full()
                .min_w_0()
                .px(design::COLUMN_MARGIN)
                .child(
                    v_flex()
                        .mx_auto()
                        .w_full()
                        .min_w_0()
                        .max_w(design::COLUMN_WIDTH)
                        .px(design::COLUMN_INSET)
                        .py_2()
                        .gap_1()
                        .border_b_1()
                        .border_color(cx.theme().colors().border_variant)
                        .debug_selector(|| "subagent-header".into())
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .flex_wrap()
                                .gap_2()
                                .items_center()
                                .child(back)
                                .child(self.state_icon(state, cx))
                                .child(
                                    div()
                                        .min_w_0()
                                        .debug_selector(|| "subagent-name".into())
                                        .child(
                                            Label::new(name)
                                                .size(LabelSize::Default)
                                                .weight(FontWeight::SEMIBOLD)
                                                .truncate(),
                                        ),
                                )
                                .children(
                                    role.map(|role| part("subagent-role", role, Color::Accent)),
                                )
                                .children(model.map(|model| {
                                    part(
                                        "subagent-model",
                                        model,
                                        if is_fallback {
                                            Color::Warning
                                        } else {
                                            Color::Accent
                                        },
                                    )
                                }))
                                .child(div().flex_1())
                                .when(!numbers.is_empty(), |this| {
                                    this.child(part(
                                        "subagent-stats",
                                        numbers.into(),
                                        Color::Placeholder,
                                    ))
                                })
                                .children(stop),
                        )
                        .children(model_line.map(|line| {
                            part(
                                "subagent-model-line",
                                line.into(),
                                if is_fallback {
                                    Color::Warning
                                } else {
                                    Color::Placeholder
                                },
                            )
                        })),
                )
                .into_any_element(),
        )
    }

    fn render_subagent_row(
        &self,
        row: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(opened) = &self.opened else {
            return div().into_any_element();
        };
        let entry_count = opened.entry_count;
        let part = match row.checked_sub(TASK_ROW + 1) {
            None => Some(CardPart::Task),
            Some(place) if place < entry_count => {
                if opened.texts.contains_key(&CardPart::Message(place)) {
                    Some(CardPart::Message(place))
                } else {
                    Some(CardPart::Thought(place))
                }
            }
            Some(place) => (place == entry_count + 1).then_some(CardPart::Reply),
        };
        if let Some(text) = part.and_then(|part| opened.texts.get(&part))
            && text.markdown.read(cx).is_parsing()
        {
            text.markdown
                .update(cx, |markdown, cx| markdown.parse_before_first_draw(cx));
        }
        let content = self.render_subagent_content(opened, row, window, cx);
        let content = design::column()
            .px(design::COLUMN_INSET)
            .pt(if row == 0 {
                design::FIRST_BLOCK_GAP
            } else {
                design::BLOCK_GAP
            })
            .children(content);
        let timeline = cx.weak_entity();
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .px(design::COLUMN_MARGIN)
            .child(
                right_click_menu(("subagent-row-menu", row))
                    .trigger(move |_, _, _| content)
                    .maybe_menu(move |window, cx| {
                        timeline
                            .update(cx, |this, cx| this.subagent_row_menu(row, window, cx))
                            .ok()
                    }),
            )
            .into_any_element()
    }

    fn subagent_row_menu(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ContextMenu> {
        let (copy_label, text, selection, link, conversation) = {
            let Some(opened) = self.opened.as_ref() else {
                return ContextMenu::build(window, cx, |menu, _, _| menu);
            };
            let thread = self.thread.read(cx);
            let subject = Subject::find(thread, &opened.key);
            let entries = subject
                .as_ref()
                .map(|subject| subject.entries(&opened.transcript))
                .unwrap_or_default();
            let look = match &opened.key {
                EntryKey::ChildSession(_) => match ToolLook::of(thread.harness) {
                    ToolLook::Kiro => ToolLook::Kiro,
                    ToolLook::Plain | ToolLook::Omp => ToolLook::Plain,
                },
                EntryKey::Subagent { .. } => ToolLook::Omp,
                EntryKey::Tool(_)
                | EntryKey::Thought { .. }
                | EntryKey::User { .. }
                | EntryKey::Notice { .. }
                | EntryKey::Steps(_) => ToolLook::Plain,
            };
            let mut copy_label = "Copy Message";
            let mut text = None;
            let mut markdown = None;
            if row == TASK_ROW {
                if let Some(subject) = subject.as_ref() {
                    text = subject
                        .task(&opened.transcript)
                        .filter(|task| !task.trim().is_empty())
                        .map(str::to_string);
                }
                markdown = opened
                    .texts
                    .get(&CardPart::Task)
                    .map(|text| text.markdown.clone());
            } else if let Some(place) = row.checked_sub(TASK_ROW + 1) {
                if let Some(entry) = entries.get(place) {
                    match entry {
                        ChildEntry::Message(message) | ChildEntry::Received(message) => {
                            if !message.trim().is_empty() {
                                text = Some(message.clone());
                            }
                            if matches!(entry, ChildEntry::Message(_)) {
                                markdown = opened
                                    .texts
                                    .get(&CardPart::Message(place))
                                    .map(|text| text.markdown.clone());
                            }
                        }
                        ChildEntry::Thought(message) => {
                            if !message.trim().is_empty() {
                                text = Some(message.clone());
                            }
                            markdown = opened
                                .texts
                                .get(&CardPart::Thought(place))
                                .map(|text| text.markdown.clone());
                        }
                        ChildEntry::Tool(tool) => {
                            copy_label = "Copy Output";
                            text = super::row_menu::tool_text(tool, look);
                        }
                        ChildEntry::Child(_) => {}
                    }
                } else if place == entries.len() + 1 {
                    if let Some(subject) = subject.as_ref() {
                        text = subject
                            .report(&opened.transcript)
                            .filter(|report| !report.trim().is_empty())
                            .map(str::to_string);
                    }
                    markdown = opened
                        .texts
                        .get(&CardPart::Reply)
                        .map(|text| text.markdown.clone());
                }
            }
            let selection = markdown
                .as_ref()
                .and_then(|markdown| markdown.read(cx).context_menu_selected_text().cloned());
            let link = markdown
                .as_ref()
                .and_then(|markdown| markdown.read(cx).context_menu_link().cloned());
            let conversation = subagent_conversation_text(subject.as_ref(), opened, entries);
            (copy_label, text, selection, link, conversation)
        };
        let timeline = cx.weak_entity();
        ContextMenu::build(window, cx, move |menu, _, _| {
            let to_top = timeline.clone();
            let to_end = timeline.clone();
            menu.when_some(selection, |menu, selection| {
                menu.entry("Copy Selection", None, move |_, cx| {
                    super::row_menu::copy(selection.to_string(), cx)
                })
            })
            .when_some(link, |menu, link| {
                menu.entry("Copy Link", None, move |_, cx| {
                    super::row_menu::copy(link.to_string(), cx)
                })
            })
            .when_some(text, |menu, text| {
                menu.entry(copy_label, None, move |_, cx| {
                    super::row_menu::copy(text.clone(), cx)
                })
            })
            .entry("Copy Conversation as Markdown", None, move |_, cx| {
                super::row_menu::copy(conversation.clone(), cx)
            })
            .separator()
            .entry("Scroll to Top", None, move |_, cx| {
                to_top.update(cx, |this, cx| this.scroll_to_row(0, cx)).ok();
            })
            .entry("Scroll to Bottom", None, move |_, cx| {
                to_end.update(cx, |this, cx| this.follow_end(cx)).ok();
            })
        })
    }

    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn render_subagent_content(
        &self,
        opened: &OpenedSubagent,
        row: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let subject = Subject::find(thread, &opened.key)?;
        let (id, cache_key, look) = match &opened.key {
            EntryKey::ChildSession(id) => {
                let look = match ToolLook::of(thread.harness) {
                    ToolLook::Kiro => ToolLook::Kiro,
                    ToolLook::Plain | ToolLook::Omp => ToolLook::Plain,
                };
                (id.clone(), id.clone(), look)
            }
            EntryKey::Subagent { tool, subagent } => (
                subagent.clone(),
                SharedString::from(format!("{tool}/{subagent}")),
                ToolLook::Omp,
            ),
            EntryKey::Tool(_)
            | EntryKey::Thought { .. }
            | EntryKey::User { .. }
            | EntryKey::Notice { .. }
            | EntryKey::Steps(_) => return None,
        };
        let entries = subject.entries(&opened.transcript);
        let text_of = |part: CardPart, copy_id: Option<String>| {
            opened
                .texts
                .get(&part)
                .map(|text| self.markdown_block(&text.markdown, part, copy_id, cx))
        };
        let labelled =
            |label: &'static str, selector: String, text_selector: String, text: AnyElement| {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .debug_selector(move || selector)
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                    .child(
                        div()
                            .debug_selector(move || text_selector)
                            .w_full()
                            .min_w_0()
                            .child(text),
                    )
                    .into_any_element()
            };
        let Some(place) = row.checked_sub(TASK_ROW + 1) else {
            return text_of(CardPart::Task, None).map(|task| {
                labelled(
                    "Task",
                    format!("thread-child-task-{id}"),
                    format!("thread-child-task-text-{id}"),
                    task,
                )
            });
        };
        if let Some(entry) = entries.get(place) {
            let said = |part: CardPart| {
                let selector = format!("thread-child-said-{id}-{part:?}");
                text_of(part, None).map(|text| {
                    div()
                        .debug_selector(move || selector)
                        .w_full()
                        .min_w_0()
                        .child(text)
                        .into_any_element()
                })
            };
            return match entry {
                ChildEntry::Message(_) => said(CardPart::Message(place)),
                ChildEntry::Thought(thought) => {
                    let selector = format!("thread-child-said-{id}-Thought({place})");
                    text_of(CardPart::Thought(place), None).map(|text| {
                        let preview = thought_preview(thought).unwrap_or_else(|| "Thought".into());
                        let row = h_flex()
                            .w_full()
                            .min_w_0()
                            .min_h(px(28.))
                            .gap_2()
                            .child(
                                Icon::new(IconName::ToolThink)
                                    .size(IconSize::Medium)
                                    .color(Color::Muted),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Label::new(preview)
                                        .size(LabelSize::Default)
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                            );
                        v_flex()
                            .debug_selector(move || selector)
                            .w_full()
                            .min_w_0()
                            .child(on_rail(
                                v_flex()
                                    .w_full()
                                    .min_w_0()
                                    .child(row)
                                    .child(div().w_full().min_w_0().pb_2().child(text)),
                                cx.theme().colors().border_variant,
                            ))
                            .into_any_element()
                    })
                }
                ChildEntry::Received(text) => {
                    let selector = format!("thread-child-received-{id}-{place}");
                    Some(
                        h_flex()
                            .debug_selector(move || selector)
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .items_start()
                            .child(
                                Icon::new(IconName::ArrowRight)
                                    .size(IconSize::Small)
                                    .color(Color::Placeholder),
                            )
                            .child(
                                Label::new(text.clone())
                                    .flex_1()
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                            .into_any_element(),
                    )
                }
                ChildEntry::Tool(tool) => {
                    Some(self.render_child_tool(&id, &cache_key, place, tool, look, window, cx))
                }
                ChildEntry::Child(child) => {
                    let now = cx.background_executor().now();
                    let label = thread
                        .children
                        .get(child)
                        .map(|grandchild| {
                            format!(
                                "{} · {}",
                                grandchild.label(),
                                child_summary(
                                    grandchild,
                                    now.saturating_duration_since(grandchild.started),
                                )
                            )
                        })
                        .unwrap_or_else(|| child.to_string());
                    Some(
                        activity_line(
                            SharedString::from(format!("subagent-{id}-{place}")),
                            Icon::new(IconName::UserGroup)
                                .size(IconSize::Medium)
                                .color(Color::Muted)
                                .into_any_element(),
                            label.into(),
                            None,
                            None,
                            false,
                            cx,
                            |_, _, _| {},
                        )
                        .into_any_element(),
                    )
                }
            };
        }
        match place - entries.len() {
            0 => subject
                .subagent()
                .filter(|_| entries.is_empty())
                .and_then(|subagent| render_progress(&id, subagent)),
            1 => text_of(CardPart::Reply, Some(format!("report-{id}"))).map(|report| {
                let label = if subject.state(thread).is_running() {
                    "Output"
                } else {
                    "Report"
                };
                labelled(
                    label,
                    format!("thread-child-report-{id}"),
                    format!("thread-child-report-text-{id}"),
                    report,
                )
            }),
            _ => {
                let error = match &subject {
                    Subject::Child(child) => child.error.clone(),
                    Subject::Task { .. } => opened.read_error.clone(),
                }?;
                let selector = format!("thread-child-transcript-error-{id}");
                Some(
                    div()
                        .debug_selector(move || selector)
                        .w_full()
                        .min_w_0()
                        .child(
                            Label::new(error)
                                .size(LabelSize::Default)
                                .color(Color::Error),
                        )
                        .into_any_element(),
                )
            }
        }
    }

    fn render_child_tool(
        &self,
        child_id: &SharedString,
        cache_key: &SharedString,
        row: usize,
        tool: &ToolEntry,
        look: ToolLook,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let prepared = self.tools.prepare(Some(cache_key), look, tool, true);
        let command = prepared.summary.command;
        let line = activity_line(
            SharedString::from(format!("subagent-tool-{cache_key}-{}", tool.id)),
            self.tool_status_icon(tool, cx),
            prepared.summary.label.clone(),
            prepared.summary.detail.clone().map(tool_detail),
            None,
            command,
            cx,
            |_, _, _| {},
        );
        let details = prepared
            .sections
            .as_ref()
            .filter(|sections| !sections.is_empty())
            .map(|sections| {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .pt_1()
                    .pb_2()
                    .gap_2()
                    .children(render_sections(
                        &format!("child-{cache_key}-{}", tool.id),
                        sections,
                        &self.thread.read(cx).directory,
                        Some(&prepared.summary.label),
                        window,
                        cx,
                    ))
            });
        let row_selector = format!("thread-child-tool-{child_id}-{row}");
        v_flex()
            .w_full()
            .min_w_0()
            .debug_selector(move || row_selector)
            .child(on_rail(
                v_flex().w_full().min_w_0().child(line).children(details),
                cx.theme().colors().border_variant,
            ))
            .into_any_element()
    }
}

fn subagent_conversation_text(
    subject: Option<&Subject<'_>>,
    opened: &OpenedSubagent,
    entries: &[ChildEntry],
) -> String {
    use std::fmt::Write as _;

    let mut conversation = String::new();
    if let Some(task) = subject.and_then(|subject| subject.task(&opened.transcript))
        && !task.trim().is_empty()
    {
        write!(conversation, "## Task\n\n{}\n\n", task.trim()).ok();
    }
    for entry in entries {
        let text = match entry {
            ChildEntry::Message(text) | ChildEntry::Received(text) => text.trim(),
            ChildEntry::Thought(_) | ChildEntry::Tool(_) | ChildEntry::Child(_) => continue,
        };
        if !text.is_empty() {
            write!(conversation, "{text}\n\n").ok();
        }
    }
    if let Some(report) = subject.and_then(|subject| subject.report(&opened.transcript))
        && !report.trim().is_empty()
    {
        write!(conversation, "## Report\n\n{}\n\n", report.trim()).ok();
    }
    conversation.truncate(conversation.trim_end().len());
    conversation
}

fn render_progress(id: &SharedString, subagent: &Subagent) -> Option<AnyElement> {
    let activity = subagent
        .activity
        .clone()
        .filter(|activity| !activity.trim().is_empty());
    if activity.is_none() && subagent.recent_tools.is_empty() {
        return None;
    }
    let selector = format!("subagent-progress-{id}");
    Some(
        v_flex()
            .debug_selector(move || selector)
            .w_full()
            .min_w_0()
            .gap_0p5()
            .children(activity.map(|activity| {
                let selector = format!("subagent-progress-activity-{id}");
                div().debug_selector(move || selector).min_w_0().child(
                    Label::new(activity)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            }))
            .children(
                subagent
                    .recent_tools
                    .iter()
                    .enumerate()
                    .map(|(place, tool)| {
                        let selector = format!("subagent-progress-tool-{id}-{place}");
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
                    }),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use agent_client_protocol_schema::v1::{ToolCallStatus, ToolKind};

    use super::*;

    fn child(state: ChildState, stop_reason: Option<&str>, tools: usize) -> ChildSession {
        ChildSession {
            thought_message_id: None,
            id: "c".into(),
            parent: "p".into(),
            title: None,
            description: None,
            state,
            stop_reason: stop_reason.map(|reason| reason.to_string().into()),
            error: None,
            cwd: None,
            can_cancel: false,
            model: None,
            effort: None,
            task: None,
            answer: None,
            entries: (0..tools)
                .map(|index| {
                    ChildEntry::Tool(ToolEntry {
                        id: index.to_string().into(),
                        title: "Tool".into(),
                        kind: ToolKind::Other,
                        status: ToolCallStatus::Completed,
                        paths: Vec::new(),
                        diffs: Vec::new(),
                        output: None,
                        raw_output: None,
                        raw_input: None,
                        tool_name: None,
                        failure: None,
                        background: false,
                        line: None,
                        images: Vec::new(),
                        readings: Default::default(),
                    })
                })
                .collect(),
            started: Instant::now(),
            duration: None,
            timed: true,
        }
    }

    #[test]
    fn a_finished_subagent_says_done() {
        let summary = child_summary(
            &child(ChildState::Idle, Some("end_turn"), 12),
            Duration::from_secs(45),
        );
        assert_eq!(summary, "Done (12 tool uses · 45s)");
    }

    #[test]
    fn one_tool_use_is_singular() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 1), Duration::ZERO),
            "Done (1 tool use · 0s)"
        );
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::ZERO),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn the_verb_follows_how_the_subagent_ended() {
        let verb = |state: ChildState, stop_reason: Option<&str>| {
            child_summary(&child(state, stop_reason, 0), Duration::ZERO)
                .split(' ')
                .next()
                .map(ToOwned::to_owned)
        };
        assert_eq!(
            verb(ChildState::Idle, Some("error")).as_deref(),
            Some("Failed")
        );
        assert_eq!(
            verb(ChildState::Idle, Some("cancelled")).as_deref(),
            Some("Stopped")
        );
        assert_eq!(
            verb(ChildState::Unknown, None).as_deref(),
            Some("Interrupted")
        );
        assert_eq!(verb(ChildState::Running, None).as_deref(), Some("Working"));
        assert_eq!(
            verb(ChildState::NeedsInput, None).as_deref(),
            Some("Working")
        );
        assert_eq!(
            verb(ChildState::Idle, Some("max_tokens")).as_deref(),
            Some("Done")
        );
    }

    #[test]
    fn a_subagent_of_unknown_duration_shows_none() {
        let mut replayed = child(ChildState::Idle, Some("end_turn"), 1);
        replayed.timed = false;
        assert_eq!(
            child_summary(&replayed, Duration::from_secs(5)),
            "Done (1 tool use)"
        );
    }

    #[test]
    fn a_recorded_duration_wins_over_the_time_elapsed() {
        let mut finished = child(ChildState::Idle, None, 0);
        finished.duration = Some(Duration::from_secs(90));
        assert_eq!(
            child_summary(&finished, Duration::from_secs(5)),
            "Done (0 tool uses · 1m 30s)"
        );
    }

    #[test]
    fn only_tools_count_as_tool_uses() {
        let mut working = child(ChildState::Running, None, 2);
        working.entries.push(ChildEntry::Message("text".into()));
        working.entries.push(ChildEntry::Child("grandchild".into()));
        assert_eq!(
            child_summary(&working, Duration::from_secs(3)),
            "Working (2 tool uses · 3s)"
        );
    }

    #[test]
    fn child_summary_uses_elapsed_when_duration_is_unset() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::from_secs(5)),
            "Done (0 tool uses · 5s)"
        );
    }

    #[test]
    fn child_summary_prefers_recorded_duration_over_elapsed() {
        let mut finished = child(ChildState::Idle, None, 0);
        finished.duration = Some(Duration::from_secs(2));
        assert_eq!(
            child_summary(&finished, Duration::from_secs(999)),
            "Done (0 tool uses · 2s)"
        );
    }

    #[test]
    fn child_summary_running_ignores_error_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Running, Some("error"), 1),
                Duration::ZERO
            ),
            "Working (1 tool use · 0s)"
        );
    }

    #[test]
    fn child_summary_unknown_ignores_error_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Unknown, Some("error"), 1),
                Duration::ZERO
            ),
            "Interrupted (1 tool use · 0s)"
        );
    }

    #[test]
    fn child_summary_unknown_ignores_cancelled_stop_reason() {
        assert_eq!(
            child_summary(
                &child(ChildState::Unknown, Some("cancelled"), 2),
                Duration::from_secs(1)
            ),
            "Interrupted (2 tool uses · 1s)"
        );
    }

    #[test]
    fn child_summary_unknown_state_reads_interrupted() {
        assert_eq!(
            child_summary(&child(ChildState::Unknown, None, 3), Duration::from_secs(2)),
            "Interrupted (3 tool uses · 2s)"
        );
    }

    #[test]
    fn child_summary_needs_input_reads_working() {
        assert_eq!(
            child_summary(
                &child(ChildState::NeedsInput, None, 1),
                Duration::from_secs(4)
            ),
            "Working (1 tool use · 4s)"
        );
    }

    #[test]
    fn child_summary_running_stop_reason_end_turn_reads_working() {
        assert_eq!(
            child_summary(
                &child(ChildState::Running, Some("end_turn"), 0),
                Duration::from_secs(1)
            ),
            "Working (0 tool uses · 1s)"
        );
    }

    #[test]
    fn child_summary_idle_with_error_failed() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, Some("error"), 0), Duration::ZERO),
            "Failed (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_idle_with_cancelled_stopped() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, Some("cancelled"), 0),
                Duration::ZERO
            ),
            "Stopped (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_idle_without_stop_reason_done() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 0), Duration::ZERO),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_minutes_duration() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 1), Duration::from_secs(90)),
            "Done (1 tool use · 1m 30s)"
        );
    }

    #[test]
    fn child_summary_hour_duration_stays_minutes() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, None, 1),
                Duration::from_secs(3_661)
            ),
            "Done (1 tool use · 61m 1s)"
        );
    }

    #[test]
    fn child_summary_subsecond_duration_truncates() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, None, 0),
                Duration::from_millis(999)
            ),
            "Done (0 tool uses · 0s)"
        );
    }

    #[test]
    fn child_summary_large_tool_count_is_plural() {
        assert_eq!(
            child_summary(&child(ChildState::Idle, None, 150), Duration::from_secs(10)),
            "Done (150 tool uses · 10s)"
        );
    }

    #[test]
    fn child_summary_stopped_with_tools_and_minutes() {
        assert_eq!(
            child_summary(
                &child(ChildState::Idle, Some("cancelled"), 4),
                Duration::from_secs(125)
            ),
            "Stopped (4 tool uses · 2m 5s)"
        );
    }

    #[test]
    fn child_summary_interrupted_with_recorded_duration() {
        let mut interrupted = child(ChildState::Unknown, None, 2);
        interrupted.duration = Some(Duration::from_secs(7));
        assert_eq!(
            child_summary(&interrupted, Duration::from_secs(100)),
            "Interrupted (2 tool uses · 7s)"
        );
    }
}
