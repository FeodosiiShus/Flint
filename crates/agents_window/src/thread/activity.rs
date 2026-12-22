//! What a thread is busy with, and what that means for its status, for the
//! messages sent meanwhile, and for Stop.
//!
//! [`AgentThread::status`] always follows from three facts: whether something
//! waits on the user, whether a session is being opened, and whether a turn
//! runs. An agent may ask for a permission without a turn, as Claude Code's
//! background tasks do, so none of them stands in for another.

use std::time::{Duration, Instant};

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES, ContentBlock};
use gpui::{Context, SharedString, Task};
use serde_json::Value;
use util::ResultExt as _;

use super::{
    AgentThread, SessionCost, ThreadEntry, ThreadEvent, ThreadOption, ThreadStatus,
    TranscriptState, UNTITLED,
    elicitation::{Elicitation, ElicitationResponse},
    text_of,
};
use crate::{acp, harness::Harness};

/// How long an agent may take to end a turn it was told to stop before Stop
/// ends the agent itself.
pub(super) const STOP_PATIENCE: Duration = Duration::from_secs(10);

const STOPPED: &str = "Stopped";

/// A prompt the agent works on.
pub(super) struct RunningTurn {
    pub started: Instant,
    /// What the session had cost when the turn started.
    pub cost_before: Option<f64>,
    /// What messages sent during the turn do.
    pub messages: MidTurnMessages,
    stop: StopRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MidTurnMessages {
    /// They join the turn when the agent can take them.
    Join,
    /// They wait for its end: the turn only runs one of Flint's commands.
    Wait,
    /// They wait off the transcript, which the turn is about to empty.
    Hold,
}

enum StopRequest {
    None,
    Asked {
        _patience: Task<()>,
    },
    /// The agent goes on although it had [`STOP_PATIENCE`] to stop.
    Overdue,
}

impl RunningTurn {
    pub(super) fn new(cost: Option<&SessionCost>, messages: MidTurnMessages) -> Self {
        Self {
            started: Instant::now(),
            cost_before: cost.map(|cost| cost.amount),
            messages,
            stop: StopRequest::None,
        }
    }

    pub(super) fn is_stopping(&self) -> bool {
        !matches!(self.stop, StopRequest::None)
    }
}

/// A session being opened. The thread counts as starting until the agent
/// also knows the options the user chose.
pub(super) enum Loading {
    /// The thread's first session, which is new: nothing is replayed.
    First,
    /// The thread's first session, which the agent replays.
    Restored,
    /// A copy of the current session, which stays in view until the copy is
    /// there.
    Fork,
    /// Another session, whose transcript already takes the place of this one.
    Switch(Box<PreviousSession>),
    /// The current session again, whose transcript the agent replays.
    Reload(Box<PreviousSession>),
}

/// How opening a session ended.
pub(super) enum LoadingEnd {
    Opened,
    Failed(SharedString),
    /// The user pressed Stop.
    Stopped,
}

/// The session a switch leaves, to go back to when it fails.
pub(super) struct PreviousSession {
    pub id: Option<schema::SessionId>,
    pub title: SharedString,
    pub has_agent_title: bool,
    pub cost: Option<SessionCost>,
    pub credits: Option<f64>,
    pub options: Vec<ThreadOption>,
    pub transcript: TranscriptState,
}

/// A message handed to the agent, which some agents echo as an update.
pub(super) struct SentMessage {
    pub text: String,
    /// The transcript entry that already shows it.
    pub entry: Option<usize>,
}

impl SentMessage {
    fn holds(&self, content: &ContentBlock) -> bool {
        match content {
            ContentBlock::Text(text) => self.text.contains(text.text.trim()),
            ContentBlock::ResourceLink(link) => self.text.contains(&link.name),
            _ => false,
        }
    }
}

impl AgentThread {
    fn derived_status(&self) -> ThreadStatus {
        if !self.permissions.is_empty() || !self.elicitations.is_empty() {
            ThreadStatus::NeedsApproval
        } else if self.loading.is_some() {
            ThreadStatus::Starting
        } else if let Some(turn) = &self.turn {
            ThreadStatus::Working {
                since: turn.started,
            }
        } else {
            ThreadStatus::Idle
        }
    }

    /// Works the status out again after something it follows from changed.
    pub(super) fn settle_status(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.status,
            ThreadStatus::Failed(_) | ThreadStatus::Closed(_)
        ) {
            return;
        }
        let status = self.derived_status();
        if self.status != status {
            self.status = status;
            cx.emit(ThreadEvent::StatusChanged);
        }
        cx.notify();
    }

    /// Whether the running turn was told to stop, so that what it still asks
    /// is not worth a question.
    pub(super) fn is_stopping(&self) -> bool {
        self.turn.as_ref().is_some_and(RunningTurn::is_stopping)
    }

    /// Whether the agent's process ended, though the thread may not have been
    /// told yet.
    pub(super) fn is_agent_gone(&self) -> bool {
        self.connection
            .as_ref()
            .is_none_or(|connection| connection.is_closed())
    }

    pub(super) fn is_in_turn(&self) -> bool {
        self.turn.is_some() || matches!(self.status, ThreadStatus::Working { .. })
    }

    /// Whether the agent can take a prompt now. A permission a background
    /// task waits on does not stand in the way.
    pub(super) fn can_start_turn(&self) -> bool {
        let is_open = match self.status {
            ThreadStatus::Idle | ThreadStatus::NeedsApproval => true,
            ThreadStatus::Starting
            | ThreadStatus::Working { .. }
            | ThreadStatus::Failed(_)
            | ThreadStatus::Closed(_) => false,
        };
        is_open
            && self.turn.is_none()
            && self.loading.is_none()
            && self.session_id.is_some()
            && !self.is_agent_gone()
    }

    /// Whether messages stay off the transcript for now, because it is being
    /// replaced or replayed and they would end up in the middle of it.
    pub(super) fn holds_messages(&self) -> bool {
        let is_replaced = match &self.loading {
            Some(Loading::Restored | Loading::Fork | Loading::Switch(_) | Loading::Reload(_)) => {
                true
            }
            Some(Loading::First) | None => false,
        };
        is_replaced
            || self
                .turn
                .as_ref()
                .is_some_and(|turn| turn.messages == MidTurnMessages::Hold)
    }

    /// Whether a message can join the running turn, in the agent's own way.
    pub(super) fn turn_takes_messages(&self) -> bool {
        self.is_in_turn()
            && !self.is_stopping()
            && self
                .turn
                .as_ref()
                .is_none_or(|turn| turn.messages == MidTurnMessages::Join)
    }

    pub(super) fn show_user_message(&mut self, text: &str, cx: &mut Context<Self>) {
        self.entries.push(ThreadEntry::User {
            text: text.to_string().into(),
        });
        if !self.has_agent_title && self.title == UNTITLED {
            self.title = crate::harness::session_title(Some(text));
            cx.emit(ThreadEvent::TitleChanged);
        }
    }

    /// Shows the messages kept off the transcript, and queues them.
    pub(super) fn release_held_messages(&mut self, cx: &mut Context<Self>) {
        for text in std::mem::take(&mut self.held_messages) {
            self.show_user_message(&text, cx);
            self.queue(text);
        }
    }

    /// Runs what waited for the session to be free: omp's commands typed
    /// during a turn, then the queued messages.
    pub(super) fn run_waiting_work(&mut self, cx: &mut Context<Self>) {
        while self.can_start_turn() && !self.omp.extension.deferred.is_empty() {
            let command = self.omp.extension.deferred.remove(0);
            self.send(command, cx);
        }
        if self.can_start_turn()
            && let Some(prompt) = self.queued_prompt.take()
        {
            self.run_turn(prompt, cx);
        }
    }

    /// Notes a message handed to the agent, to know it again when the agent
    /// echoes it.
    pub(super) fn note_sent_message(&mut self, text: &str) {
        let entry = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::User { .. }));
        self.sent_messages.push(SentMessage {
            text: text.to_string(),
            entry,
        });
    }

    /// Shows a user message the agent reports: replayed, sent from
    /// elsewhere, or an echo of one that shows already.
    pub(super) fn apply_user_message(&mut self, chunk: schema::ContentChunk) {
        let id = chunk
            .message_id
            .as_ref()
            .map(|id| id.0.to_string())
            .or_else(|| super::kiro::message_id_of(chunk.meta.as_ref()));
        let continues_echo = id.is_some() && self.echoed_message_id == id;
        let echoed = self
            .sent_messages
            .iter()
            .find(|sent| sent.holds(&chunk.content))
            .map(|sent| sent.entry);
        if continues_echo || echoed.is_some() {
            self.echoed_message_id = id;
            self.note_kiro_user_message(chunk.meta.as_ref(), echoed.flatten());
            return;
        }
        if let Some(text) = text_of(&chunk.content) {
            let last = self.entries.len().checked_sub(1);
            let continues = self
                .reported_message
                .as_ref()
                .is_some_and(|(entry, reported)| Some(*entry) == last && *reported == id);
            match self.entries.last_mut() {
                Some(ThreadEntry::User { text: existing }) if continues => {
                    *existing = format!("{existing}{text}").into();
                }
                _ => {
                    self.reported_message = Some((self.entries.len(), id));
                    self.entries.push(ThreadEntry::User { text: text.into() });
                }
            }
        }
        self.note_kiro_user_message(chunk.meta.as_ref(), None);
    }

    /// Marks what still runs as cancelled: nothing will report its end. A
    /// tool the agent does report on afterwards shows what it says.
    pub(super) fn cancel_open_tools(&mut self) {
        let own_tools = self.entries.iter_mut().filter_map(|entry| match entry {
            ThreadEntry::Tool(tool) => Some(tool),
            _ => None,
        });
        for tool in own_tools {
            tool.cancel_if_open();
        }
        self.refresh_changed_files();
    }

    /// Answers the permissions and forms of `asked_by` as cancelled; it gets
    /// the subagent that asks, if one does.
    pub(super) fn turn_down_requests(&mut self, asked_by: impl Fn(&Self, Option<&str>) -> bool) {
        let (permissions, kept) = std::mem::take(&mut self.permissions)
            .into_iter()
            .partition::<Vec<_>, _>(|permission| {
                asked_by(self, permission.child_session.as_deref())
            });
        self.permissions = kept;
        let (elicitations, kept) = std::mem::take(&mut self.elicitations)
            .into_iter()
            .partition::<Vec<Elicitation>, _>(|elicitation| {
                let child = elicitation
                    .session_id
                    .as_deref()
                    .filter(|session| self.children.contains(session));
                asked_by(self, child)
            });
        self.elicitations = kept;
        for permission in permissions {
            self.cancel_permission(permission.request_id);
        }
        for elicitation in elicitations {
            self.cancel_elicitation(elicitation.request_id);
        }
    }

    pub(super) fn cancel_permission(&self, request_id: Value) {
        if let Some(connection) = &self.connection {
            connection
                .respond(
                    request_id,
                    schema::RequestPermissionResponse::new(
                        schema::RequestPermissionOutcome::Cancelled,
                    ),
                )
                .log_err();
        }
    }

    pub(super) fn cancel_elicitation(&self, request_id: Value) {
        if let Some(connection) = &self.connection {
            connection
                .respond(request_id, ElicitationResponse::Cancel.to_json())
                .log_err();
        }
    }

    /// `$/cancel_request`: takes away the card of a request the agent no
    /// longer waits on.
    pub(super) fn withdraw_request(&mut self, request_id: &Value, cx: &mut Context<Self>) {
        let open = self.permissions.len() + self.elicitations.len();
        self.permissions
            .retain(|permission| permission.request_id != *request_id);
        self.elicitations
            .retain(|elicitation| elicitation.request_id != *request_id);
        if self.permissions.len() + self.elicitations.len() == open {
            return;
        }
        if let Some(connection) = &self.connection {
            connection
                .respond_error(
                    request_id.clone(),
                    acp::REQUEST_CANCELLED,
                    "Request cancelled",
                )
                .log_err();
        }
        self.settle_status(cx);
    }

    /// Stops the running turn, or goes back to the session before the one
    /// being opened. Once the agent has ignored that for a while, it ends the
    /// agent.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.harness == Harness::Omp {
            self.pause_omp_loop();
            self.omp.extension.deferred.clear();
        }
        let has_no_other_session = match &self.loading {
            Some(Loading::First | Loading::Restored | Loading::Reload(_)) => true,
            Some(Loading::Fork | Loading::Switch(_)) | None => false,
        };
        if has_no_other_session {
            // There is no other session to go back to, and what the agent
            // still replays cannot be told from what it says next.
            self.end_agent(cx);
            return;
        }
        if self.loading.is_some() {
            self.finish_loading(LoadingEnd::Stopped, cx);
            return;
        }
        self.release_held_messages(cx);
        self.queued_prompt = None;
        self.pending_images.clear();
        if let Some(turn) = &self.turn {
            match turn.stop {
                StopRequest::None => {}
                StopRequest::Asked { .. } => return,
                StopRequest::Overdue => {
                    self.end_agent(cx);
                    return;
                }
            }
        }
        let (Some(connection), Some(session_id)) =
            (self.connection.clone(), self.session_id.clone())
        else {
            return;
        };
        self.turn_down_requests(|_, _| true);
        connection
            .notify(
                AGENT_METHOD_NAMES.session_cancel,
                schema::CancelNotification::new(session_id),
            )
            .log_err();
        self.cancel_open_tools();
        self.children.cancel_open_tools();
        if let Some(turn) = &mut self.turn {
            turn.stop = StopRequest::Asked {
                _patience: cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(STOP_PATIENCE).await;
                    this.update(cx, |this, cx| {
                        if let Some(turn) = &mut this.turn {
                            turn.stop = StopRequest::Overdue;
                            this.push_notice(
                                "The agent has not stopped yet. Stop once more to end it.",
                                false,
                            );
                            cx.notify();
                        }
                    })
                    .ok();
                }),
            };
        }
        self.settle_status(cx);
    }

    /// Ends the agent's process, keeping the session to load again later.
    fn end_agent(&mut self, cx: &mut Context<Self>) {
        self.connection = None;
        self._turn = Task::ready(());
        self._events = Task::ready(());
        self._quota_fetch = Task::ready(());
        self._quota_timer = Task::ready(());
        self.close(ThreadStatus::Closed(STOPPED.into()), cx);
    }

    /// Ends everything that waited on the agent.
    pub(super) fn close(&mut self, status: ThreadStatus, cx: &mut Context<Self>) {
        if let Some(Loading::Switch(previous) | Loading::Reload(previous)) = self.loading.take() {
            self.return_to(*previous, cx);
        }
        self.loading_id += 1;
        self.turn = None;
        self.sent_messages.clear();
        self.effort_raise = None;
        self.pending_choices.clear();
        self.end_thoughts();
        self.cancel_open_tools();
        self.children.stop_all();
        self.permissions.clear();
        self.elicitations.clear();
        self.release_held_messages(cx);
        self.queued_prompt = None;
        self.pending_images.clear();
        self.omp.extension.deferred.clear();
        self.omp.extension.tree_loading = false;
        self.status = status;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    /// Counts the thread as starting until [`Self::finish_loading`]. The id
    /// it returns tells whoever waits on the agent whether the thread still
    /// waits for the same session.
    pub(super) fn begin_loading(&mut self, loading: Loading, cx: &mut Context<Self>) -> usize {
        self.loading = Some(loading);
        self.loading_id += 1;
        if self.status != ThreadStatus::Starting {
            self.status = ThreadStatus::Starting;
            cx.emit(ThreadEvent::StatusChanged);
        }
        self.settle_status(cx);
        self.loading_id
    }

    /// Goes on in the session that was opened or, when none was, in the one
    /// before it.
    pub(super) fn finish_loading(&mut self, end: LoadingEnd, cx: &mut Context<Self>) {
        if self.is_agent_gone() {
            // The connection's end follows, and goes back to the session
            // before this one.
            return;
        }
        let Some(loading) = self.loading.take() else {
            return;
        };
        self.loading_id += 1;
        let succeeded = matches!(end, LoadingEnd::Opened);
        let replayed_messages = match loading {
            Loading::First => Some(0),
            Loading::Restored => Some(super::kiro::checkpoints::user_messages(&self.entries)),
            Loading::Fork => None,
            Loading::Reload(previous) => {
                if !succeeded {
                    self.return_to(*previous, cx);
                }
                None
            }
            Loading::Switch(previous) => {
                if !succeeded {
                    self.return_to(*previous, cx);
                } else {
                    for permission in previous.transcript.permissions {
                        self.cancel_permission(permission.request_id);
                    }
                    for elicitation in previous.transcript.elicitations {
                        self.cancel_elicitation(elicitation.request_id);
                    }
                    if self.features.close
                        && let Some(id) = previous.id
                    {
                        self.close_session(id, cx);
                    }
                }
                None
            }
        };
        self.end_thoughts();
        match &end {
            LoadingEnd::Opened => {}
            LoadingEnd::Failed(reason) => self.push_notice(reason.clone(), true),
            LoadingEnd::Stopped => self.push_notice("Stopped.", false),
        }
        // Told only below: a thread that goes right on with a waiting message
        // was never idle for anyone.
        let settled = self.derived_status();
        self.status = settled.clone();
        if let Some(replayed_messages) = replayed_messages {
            self.watch_quota(cx);
            self.start_kiro_checkpoints(replayed_messages, cx);
        } else {
            self.finish_kiro_switch(succeeded, cx);
        }
        self.release_held_messages(cx);
        if matches!(end, LoadingEnd::Stopped) {
            self.queued_prompt = None;
            self.pending_images.clear();
        }
        self.run_waiting_work(cx);
        if self.status == settled {
            cx.emit(ThreadEvent::StatusChanged);
        }
        cx.notify();
    }

    fn return_to(&mut self, previous: PreviousSession, cx: &mut Context<Self>) {
        self.session_id = previous.id;
        self.title = previous.title;
        self.has_agent_title = previous.has_agent_title;
        self.options = previous.options;
        self.pending_choices.clear();
        self.restore_transcript(previous.transcript);
        self.cost = previous.cost;
        self.credits = previous.credits;
        cx.emit(ThreadEvent::TitleChanged);
    }
}
