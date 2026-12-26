//! What a thread is busy with, and what that means for its status, for the
//! messages sent meanwhile, and for Stop.
//!
//! [`AgentThread::status`] always follows from three facts: whether something
//! waits on the user, whether a session is being opened, and whether a turn
//! runs. An agent may ask for a permission without a turn, as Claude Code's
//! background tasks do, so none of them stands in for another.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES, ContentBlock};
use base64::Engine as _;
use gpui::{Context, Image, ImageFormat, SharedString, Task};
use serde_json::Value;
use util::ResultExt as _;

use super::{
    AgentThread, OptionCategory, SessionChange, SessionCost, ThreadEntry, ThreadEvent,
    ThreadOption, ThreadStatus, ToolCallStatus, TranscriptState, UNTITLED,
    claude::{self, ReplayedText, WorkSign},
    elicitation::{Elicitation, ElicitationResponse},
    keywords, live_token_rate,
    message_queue::{MessageQueue, UserMessage},
    omp::{OmpChooser, parse_command},
    text_of,
    transcript::{MIN_GENERATING, MessageSpeed, Transcript},
};
use crate::{acp, harness::Harness};

/// How long an agent may take to end a turn it was told to stop before Stop
/// ends the agent itself.
pub(super) const STOP_PATIENCE: Duration = Duration::from_secs(10);

const STOPPED: &str = "Stopped";
const STOPPED_NOTICE: &str = "Stopped.";
const COMPACTED_NOTICE: &str = "Compacted the conversation.";

/// How long a Stop waits for Kiro to start the prompt it is meant for.
const KIRO_CANCEL_HOLD: Duration = Duration::from_secs(2);

const UNPROMPTED_QUIET: Duration = Duration::from_secs(3);

const ASCII_CHARS_PER_TOKEN: f64 = 4.;
const OTHER_CHARS_PER_TOKEN: f64 = 2.;
const UTF8_LEADING_BYTE: u8 = 0xC0;

pub(super) fn estimated_tokens(text: &str) -> f64 {
    let (ascii, other) = text
        .bytes()
        .fold((0_usize, 0_usize), |(ascii, other), byte| {
            if byte.is_ascii() {
                (ascii + 1, other)
            } else if byte >= UTF8_LEADING_BYTE {
                (ascii, other + 1)
            } else {
                (ascii, other)
            }
        });
    ascii as f64 / ASCII_CHARS_PER_TOKEN + other as f64 / OTHER_CHARS_PER_TOKEN
}

pub(super) fn estimated_argument_tokens(argument: &Value) -> f64 {
    match argument {
        Value::String(text) => estimated_tokens(text),
        Value::Array(items) => items.iter().map(estimated_argument_tokens).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| estimated_tokens(name) + estimated_argument_tokens(value))
            .sum(),
        Value::Null | Value::Bool(_) | Value::Number(_) => 0.,
    }
}

struct ModelResponse {
    id: u64,
    began: Instant,
    ended: Instant,
    tokens: f64,
    has_message: bool,
}

impl ModelResponse {
    fn generating(&self) -> Duration {
        self.ended.saturating_duration_since(self.began)
    }
}

struct StepTool {
    input_tokens: f64,
    is_open: bool,
    /// The agent wrote while it ran, so it is no part of the current response's step.
    is_set_aside: bool,
}

impl StepTool {
    fn holds_step(&self) -> bool {
        self.is_open && !self.is_set_aside
    }
}

#[derive(Default)]
pub(super) struct Generation {
    began: Option<Instant>,
    response: Option<ModelResponse>,
    tools: HashMap<SharedString, StepTool>,
    /// When the agent took the last steering message of the step.
    steered: Option<Instant>,
    first_response: Option<u64>,
    tokens: f64,
    time: Duration,
    live_rate: Option<f64>,
}

pub(super) struct Generated {
    pub time: Duration,
    pub tokens: f64,
}

impl Generation {
    pub(super) fn begin(&mut self, now: Instant) {
        self.began = Some(now);
    }

    pub(super) fn live_rate(&self) -> Option<f64> {
        self.live_rate
    }

    pub(super) fn add_output(
        &mut self,
        tokens: f64,
        now: Instant,
        transcript: &mut Transcript,
    ) -> u64 {
        let began = *self.began.get_or_insert(now);
        let response = self.response.get_or_insert_with(|| ModelResponse {
            id: transcript.next_response_id(),
            began,
            ended: now,
            tokens: 0.,
            has_message: false,
        });
        response.ended = now;
        response.tokens += tokens;
        self.first_response.get_or_insert(response.id);
        if let Some(rate) = live_token_rate(response.generating(), response.tokens) {
            self.live_rate = Some(rate);
        }
        response.id
    }

    pub(super) fn note_steered(&mut self, now: Instant) {
        if self.tools.values().any(StepTool::holds_step) {
            self.steered = Some(now);
        }
    }

    pub(super) fn add_thought(
        &mut self,
        tokens: f64,
        now: Instant,
        transcript: &mut Transcript,
    ) -> u64 {
        self.leave_running_tools(now, transcript);
        self.add_output(tokens, now, transcript)
    }

    /// What is written while a tool of the step still runs, such as an answer beside a command
    /// that goes on, belongs to a new response: the tool's time is not writing time.
    fn leave_running_tools(&mut self, now: Instant, transcript: &mut Transcript) {
        if !self.tools.values().any(StepTool::holds_step) {
            return;
        }
        self.close_response(transcript);
        self.began = Some(self.steered.take().unwrap_or(now));
        for tool in self.tools.values_mut() {
            tool.is_set_aside |= tool.is_open;
        }
    }

    pub(super) fn add_message(
        &mut self,
        tokens: f64,
        entry: usize,
        starts_message: bool,
        now: Instant,
        transcript: &mut Transcript,
    ) {
        self.leave_running_tools(now, transcript);
        if starts_message
            && self
                .response
                .as_ref()
                .is_some_and(|response| response.has_message)
        {
            self.end_step(now, transcript);
        }
        let id = self.add_output(tokens, now, transcript);
        if let Some(response) = &mut self.response {
            response.has_message = true;
        }
        transcript.measure_message(entry, id);
    }

    pub(super) fn note_tool(
        &mut self,
        id: &str,
        input_tokens: f64,
        status: Option<ToolCallStatus>,
        is_new_call: bool,
        now: Instant,
        transcript: &mut Transcript,
    ) {
        let known = self
            .tools
            .get(id)
            .map(|tool| (tool.input_tokens, tool.is_open, tool.is_set_aside));
        if known.is_none() && !is_new_call {
            return;
        }
        let (counted, was_open, is_set_aside) = known.unwrap_or((0., true, false));
        let added = (input_tokens - counted).max(0.);
        let is_finished = matches!(
            status,
            Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
        );
        let tool = StepTool {
            input_tokens: counted + added,
            is_open: was_open && !is_finished,
            is_set_aside,
        };
        let has_ended = was_open && !tool.is_open;
        match self.tools.get_mut(id) {
            Some(known_tool) => *known_tool = tool,
            None => {
                self.tools.insert(id.to_string().into(), tool);
            }
        }
        if known.is_none() || was_open && added > 0. {
            self.add_output(added, now, transcript);
            self.publish(transcript);
        }
        if has_ended && !is_set_aside && !self.tools.values().any(StepTool::holds_step) {
            self.end_step(now, transcript);
        }
    }

    fn publish(&self, transcript: &mut Transcript) {
        if let Some(response) = &self.response
            && response.generating() >= MIN_GENERATING
        {
            transcript.set_response_speed(
                response.id,
                MessageSpeed {
                    tokens: response.tokens,
                    generating: response.generating(),
                    is_exact: false,
                },
            );
        }
    }

    fn close_response(&mut self, transcript: &mut Transcript) {
        self.publish(transcript);
        if let Some(response) = self.response.take() {
            self.tokens += response.tokens;
            self.time += response.generating();
        }
    }

    fn end_step(&mut self, now: Instant, transcript: &mut Transcript) {
        self.close_response(transcript);
        self.began = Some(self.steered.take().unwrap_or(now));
    }

    pub(super) fn finish(
        mut self,
        exact_output_tokens: Option<u64>,
        transcript: &mut Transcript,
    ) -> Generated {
        self.close_response(transcript);
        if let (Some(exact), Some(first_response)) = (exact_output_tokens, self.first_response)
            && self.tokens > 0.
        {
            transcript.make_speeds_exact(first_response, exact as f64 / self.tokens);
        }
        Generated {
            time: self.time,
            tokens: self.tokens,
        }
    }
}

struct UnpromptedWork {
    tools: Vec<schema::ToolCallId>,
    last_heard: Instant,
    _quiet_watch: Task<()>,
}

/// A prompt the agent works on, or work it took up without one.
pub(super) struct RunningTurn {
    pub started: Instant,
    /// What the session had cost when the turn started.
    pub cost_before: Option<f64>,
    /// What messages sent during the turn do.
    pub messages: MidTurnMessages,
    pub message: Option<UserMessage>,
    /// Its message goes to a session that was loaded again for it, which is tried once.
    pub resent: bool,
    pub asked_before: Vec<Value>,
    pub waiting: Duration,
    pub waiting_since: Option<Instant>,
    pub generation: Generation,
    stop: StopRequest,
    unprompted: Option<UnpromptedWork>,
    /// Whether the agent showed that it works on the prompt.
    has_started: bool,
    /// Sends the `session/cancel` that waits for the agent to start.
    held_cancel: Option<Task<()>>,
    /// A command Flint sends for its own sake, whose reply is not the agent's answer.
    pub(super) silent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MidTurnMessages {
    /// They join the turn when the agent can take them.
    Join,
    /// They wait for its end: the turn only runs one of Flint's commands.
    Wait,
}

enum StopRequest {
    None,
    Asked {
        _patience: Task<()>,
    },
    /// The agent goes on although it had [`STOP_PATIENCE`] to stop.
    Overdue,
}

fn send_cancel(connection: &acp::AcpConnection, session_id: schema::SessionId) {
    connection
        .notify(
            AGENT_METHOD_NAMES.session_cancel,
            schema::CancelNotification::new(session_id),
        )
        .log_err();
}

fn user_image(content: &ContentBlock) -> Option<Arc<Image>> {
    let ContentBlock::Image(image) = content else {
        return None;
    };
    let format = ImageFormat::from_mime_type(&image.mime_type)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(image.data.as_bytes())
        .log_err()?;
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

impl RunningTurn {
    pub(super) fn new(cost: Option<&SessionCost>, messages: MidTurnMessages) -> Self {
        Self {
            started: Instant::now(),
            cost_before: cost.map(|cost| cost.amount),
            messages,
            message: None,
            resent: false,
            asked_before: Vec::new(),
            waiting: Duration::ZERO,
            waiting_since: None,
            generation: Generation::default(),
            stop: StopRequest::None,
            unprompted: None,
            has_started: false,
            held_cancel: None,
            silent: false,
        }
    }

    fn gives_way_to_prompt(&self) -> bool {
        self.unprompted.is_some() && !self.is_stopping()
    }

    pub(super) fn is_stopping(&self) -> bool {
        !matches!(self.stop, StopRequest::None)
    }

    pub(super) fn set_waiting(&mut self, waiting: bool, now: Instant) {
        if waiting {
            if self.waiting_since.is_none() {
                self.waiting_since = Some(now);
            }
        } else if let Some(since) = self.waiting_since.take() {
            self.waiting = self
                .waiting
                .saturating_add(now.saturating_duration_since(since));
        }
    }

    pub(super) fn active_since(&self) -> Instant {
        self.started + self.waiting
    }

    pub(super) fn active_duration(&self, now: Instant) -> Duration {
        let waiting = self.waiting
            + self
                .waiting_since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        now.saturating_duration_since(self.started)
            .saturating_sub(waiting)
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
    pub picked_model: Option<SharedString>,
    pub cut_off_at: Option<usize>,
    pub transcript: TranscriptState,
    pub queue: MessageQueue,
    pub opening_prompt: Option<UserMessage>,
    pub session_is_new: bool,
    /// What it means for this session when the switch succeeds.
    pub change: SessionChange,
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
                since: turn.active_since(),
            }
        } else {
            ThreadStatus::Idle
        }
    }

    pub(super) fn open_requests(&self) -> impl Iterator<Item = &Value> {
        let permissions = self
            .permissions
            .iter()
            .map(|permission| &permission.request_id);
        let elicitations = self
            .elicitations
            .iter()
            .map(|elicitation| &elicitation.request_id);
        permissions.chain(elicitations)
    }

    /// Works the status out again after something it follows from changed.
    pub(super) fn settle_status(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.status,
            ThreadStatus::Failed(_) | ThreadStatus::Closed(_)
        ) {
            return;
        }
        let waiting = self.turn.as_ref().is_some_and(|turn| {
            self.open_requests()
                .any(|request_id| !turn.asked_before.contains(request_id))
        });
        if let Some(turn) = self.turn.as_mut() {
            let was_waiting = turn.waiting_since.is_some();
            turn.set_waiting(waiting, Instant::now());
            if waiting && !was_waiting {
                turn.generation.publish(&mut self.entries);
            } else if was_waiting && !waiting {
                turn.generation
                    .end_step(cx.background_executor().now(), &mut self.entries);
            }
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
    /// Whether the user stopped the turn that still runs.
    pub fn is_stopping(&self) -> bool {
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
            ThreadStatus::Working { .. } => self.turn.is_some(),
            ThreadStatus::Starting | ThreadStatus::Failed(_) | ThreadStatus::Closed(_) => false,
        };
        is_open
            && self
                .turn
                .as_ref()
                .is_none_or(RunningTurn::gives_way_to_prompt)
            && self.loading.is_none()
            && self.session_id.is_some()
            && !self.is_agent_gone()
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

    /// Whether `message` can join the running turn. Kiro takes only text then, and no agent
    /// runs a command or acts on a keyword that it gets that way.
    pub(super) fn turn_can_take(&self, message: &UserMessage) -> bool {
        self.turn_takes_messages()
            && !self.is_command(&message.text)
            && !keywords::needs_own_turn(self.harness, &message.text)
            && (self.supports_steering || self.kiro.is_some() && message.images.is_empty())
    }

    /// Whether `message` waits for the running turn to end when it is sent now, for which
    /// [`Self::send`] decides the same way.
    pub(crate) fn would_queue(&self, message: &UserMessage) -> bool {
        self.status.is_running()
            && !self.can_start_turn()
            && !(self.queue.is_empty() && self.turn_can_take(message))
            && !self.awaits_opening_prompt()
            && !self.runs_command_itself(&message.text)
    }

    /// Whether `text` is a command that Flint runs, for which no turn has to end.
    pub(crate) fn runs_command_itself(&self, text: &str) -> bool {
        self.flint_command(text).is_some()
            || self.runs_kiro_view_command(text)
            || self.runs_kiro_command_now(text)
            || self.runs_chooser_command(text)
            || self.is_omp_local_command(text)
    }

    pub(crate) fn runs_kiro_view_command(&self, text: &str) -> bool {
        self.harness == Harness::KiroCli && matches!(text.trim(), "/chat" | "/resume")
    }

    pub(crate) fn runs_chooser_command(&self, text: &str) -> bool {
        if self.harness != Harness::Omp {
            return parse_command(text) == Some(("model", ""))
                && !self.agent_lists_command("model")
                && self.offers_menu(OptionCategory::Model);
        }
        match self.omp_chooser(text) {
            Some(OmpChooser::Models | OmpChooser::Agents | OmpChooser::Extensions) => true,
            Some(OmpChooser::Effort) => self.offers_menu(OptionCategory::Thinking),
            None => false,
        }
    }

    fn offers_menu(&self, category: OptionCategory) -> bool {
        self.stored_model().is_none()
            && self
                .option(category)
                .is_some_and(|option| option.choices.len() > 1)
    }

    pub(super) fn is_command(&self, text: &str) -> bool {
        text.strip_prefix('/')
            .and_then(|text| text.split_whitespace().next())
            .is_some_and(|name| self.commands.iter().any(|command| command.name == name))
    }

    /// Whether a message typed now is the one a new session starts with, which
    /// shows at once as the one given to [`Self::start`] does.
    pub(super) fn awaits_opening_prompt(&self) -> bool {
        matches!(self.loading, Some(Loading::First))
            && self.opening_prompt.is_none()
            && !self
                .entries
                .iter()
                .any(|entry| matches!(entry, ThreadEntry::User { .. }))
    }

    fn name_after_first_message(&mut self, cx: &mut Context<Self>) {
        if self.has_agent_title || self.title != UNTITLED {
            return;
        }
        let first_message = self.entries.iter().find_map(|entry| match entry {
            ThreadEntry::User { text } => Some(text.as_ref()),
            ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        });
        if first_message.is_some() {
            self.title = crate::harness::session_title(first_message);
            cx.emit(ThreadEvent::TitleChanged);
        }
    }

    pub(super) fn show_user_message(&mut self, message: &UserMessage, cx: &mut Context<Self>) {
        self.push_user_message(message);
        if !self.has_agent_title && self.title == UNTITLED {
            self.title = crate::harness::session_title(Some(message.text.as_ref()));
            cx.emit(ThreadEvent::TitleChanged);
        }
    }

    /// Runs what waited for the session to be free: omp's commands typed
    /// during a turn, then the queued messages.
    pub(super) fn run_waiting_work(&mut self, cx: &mut Context<Self>) {
        while self.can_start_turn() && !self.omp.extension.deferred.is_empty() {
            let command = self.omp.extension.deferred.remove(0);
            self.send(command, cx);
        }
        if !self.can_start_turn() {
            return;
        }
        if let Some(prompt) = self.opening_prompt.take() {
            self.run_turn(prompt, cx);
        } else if let Some(message) = self.queue.pop()
            && !self.run_queued_kiro_command(&message, cx)
        {
            self.start_turn(message, cx);
        }
    }

    /// Notes a message handed to the agent, to know it again when the agent
    /// echoes it.
    pub(super) fn note_sent_message(&mut self, text: &str) {
        self.sent_model_command = text
            .trim()
            .strip_prefix("/model ")
            .map(|model| model.trim().to_string());
        let entry = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::User { .. }));
        self.sent_messages.push(SentMessage {
            text: text.to_string(),
            entry,
        });
    }

    pub(super) fn note_unprompted_work(
        &mut self,
        update: &schema::SessionUpdate,
        cx: &mut Context<Self>,
    ) {
        if self.harness != Harness::ClaudeCode || self.loading.is_some() {
            return;
        }
        let Some(sign) = claude::work_sign(update) else {
            return;
        };
        let begins = matches!(sign, WorkSign::Says | WorkSign::RunsTool(_));
        if begins && self.turn.is_none() && self.can_start_turn() {
            self.begin_unprompted_work(cx);
        }
        let Some(work) = self.turn.as_mut().and_then(|turn| turn.unprompted.as_mut()) else {
            return;
        };
        let now = cx.background_executor().now();
        match sign {
            WorkSign::Says | WorkSign::Plans => work.last_heard = now,
            WorkSign::RunsTool(id) => {
                work.last_heard = now;
                if !work.tools.contains(id) {
                    work.tools.push(id.clone());
                }
            }
            WorkSign::ReportsTool(id) => {
                if work.tools.contains(id) {
                    work.last_heard = now;
                }
            }
            WorkSign::Ends => self.finish_unprompted_work(cx),
        }
    }

    fn begin_unprompted_work(&mut self, cx: &mut Context<Self>) {
        let quiet_watch = cx.spawn(async move |this, cx| {
            let mut wait = UNPROMPTED_QUIET;
            loop {
                cx.background_executor().timer(wait).await;
                let Ok(Some(next)) = this.update(cx, |this, cx| this.end_quiet_work(cx)) else {
                    break;
                };
                wait = next;
            }
        });
        let mut turn = RunningTurn::new(self.cost.as_ref(), MidTurnMessages::Join);
        turn.asked_before = self.open_requests().cloned().collect();
        turn.unprompted = Some(UnpromptedWork {
            tools: Vec::new(),
            last_heard: cx.background_executor().now(),
            _quiet_watch: quiet_watch,
        });
        self.turn = Some(turn);
        self.last_turn_failed = false;
        self.settle_status(cx);
    }

    pub(super) fn measure_generation(
        &mut self,
        cx: &Context<Self>,
        measure: impl FnOnce(&mut Generation, Instant, &mut Transcript),
    ) {
        if self.loading.is_some() {
            return;
        }
        if let Some(turn) = &mut self.turn {
            measure(
                &mut turn.generation,
                cx.background_executor().now(),
                &mut self.entries,
            );
        }
    }

    pub(super) fn measure_message_output(
        &mut self,
        text: &str,
        starts_message: bool,
        cx: &Context<Self>,
    ) {
        let Some(entry) = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, ThreadEntry::Assistant { .. }))
        else {
            return;
        };
        let tokens = estimated_tokens(text);
        self.measure_generation(cx, |generation, now, transcript| {
            generation.add_message(tokens, entry, starts_message, now, transcript);
        });
    }

    pub(super) fn measure_tool_update(
        &mut self,
        update: &schema::ToolCallUpdate,
        is_new_call: bool,
        cx: &Context<Self>,
    ) {
        let input_tokens = update
            .fields
            .raw_input
            .as_ref()
            .map_or(0., estimated_argument_tokens);
        self.measure_generation(cx, |generation, now, transcript| {
            generation.note_tool(
                &update.tool_call_id.0,
                input_tokens,
                update.fields.status,
                is_new_call,
                now,
                transcript,
            );
        });
    }

    pub(super) fn is_kiro_child_tool(&self, id: &str, meta: Option<&schema::Meta>) -> bool {
        self.kiro.as_ref().is_some_and(|kiro| {
            super::kiro::tool_subtask_id(meta).is_some()
                && !super::kiro::tool_is_subtask_spawn(meta)
                && !kiro.subtask_tools.contains_key(id)
        })
    }

    fn end_quiet_work(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let turn = self.turn.as_ref()?;
        let work = turn.unprompted.as_ref()?;
        let quiet = cx
            .background_executor()
            .now()
            .saturating_duration_since(work.last_heard);
        if let Some(left) = UNPROMPTED_QUIET
            .checked_sub(quiet)
            .filter(|left| !left.is_zero())
        {
            return Some(left);
        }
        let runs_tool = work.tools.iter().any(|id| {
            self.tool(&id.0).is_some_and(|tool| {
                matches!(
                    tool.status,
                    ToolCallStatus::Pending | ToolCallStatus::InProgress
                )
            })
        });
        let asks = self
            .open_requests()
            .any(|request_id| !turn.asked_before.contains(request_id));
        if runs_tool || asks {
            return Some(UNPROMPTED_QUIET);
        }
        self.finish_unprompted_work(cx);
        self.publish(cx);
        None
    }

    fn finish_unprompted_work(&mut self, cx: &mut Context<Self>) {
        let Some(mut turn) = self.turn.take_if(|turn| turn.unprompted.is_some()) else {
            return;
        };
        self.flush_streamed_text(cx);
        self.end_thoughts();
        std::mem::take(&mut turn.generation).finish(None, &mut self.entries);
        self.last_turn_stopped = turn.is_stopping();
        if turn.is_stopping() {
            let children = self.children.cancel_running(cx.background_executor().now());
            self.note_child_updates(children);
            self.push_notice(STOPPED_NOTICE, false);
        }
        self.settle_status(cx);
        cx.emit(ThreadEvent::TurnFinished);
        self.run_waiting_work(cx);
    }

    /// Shows a user message the agent reports: replayed, sent from
    /// elsewhere, or an echo of one that shows already.
    pub(super) fn apply_user_message(&mut self, chunk: schema::ContentChunk) {
        if let Some(text) = text_of(&chunk.content)
            && text.trim().is_empty()
        {
            return;
        }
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
        let is_background_report = self.harness == Harness::Omp
            && !self.omp.in_terminal
            && (self.loading.is_none()
                || text_of(&chunk.content).is_some_and(|text| self.reports_omp_job(&text)));
        if is_background_report {
            if let Some(text) = text_of(&chunk.content) {
                self.settle_reported_subagents(&text);
                self.settle_reported_job(&text);
                self.push_notice(text.trim().to_string(), false);
            }
            return;
        }
        if let Some(image) = user_image(&chunk.content) {
            if self.continues_reported_message(&id) {
                if let Some(ThreadEntry::User { .. }) = self.entries.last() {
                    let index = self.entries.len().saturating_sub(1);
                    let mut images = self
                        .entries
                        .user_images(index)
                        .map(<[_]>::to_vec)
                        .unwrap_or_default();
                    images.push(image);
                    self.entries.set_user_images(index, images);
                }
            } else {
                self.reported_message = Some((self.entries.len(), id));
                self.push_user_entry("");
                let index = self.entries.len().saturating_sub(1);
                self.entries.set_user_images(index, vec![image]);
            }
            self.note_kiro_user_message(chunk.meta.as_ref(), None);
            return;
        }
        if let Some(text) = text_of(&chunk.content) {
            if self.harness == Harness::ClaudeCode && self.loading.is_some() {
                self.apply_replayed_claude_message(&text, id);
            } else {
                self.add_reported_message(&text, id);
            }
        }
        self.note_kiro_user_message(chunk.meta.as_ref(), None);
    }

    fn apply_replayed_claude_message(&mut self, text: &str, id: Option<String>) {
        let typed_before = if let Some(ThreadEntry::User { text }) = self.entries.last()
            && self.continues_reported_message(&id)
        {
            text.as_ref()
        } else {
            ""
        };
        match claude::replayed_text(text, &self.directory, typed_before) {
            ReplayedText::Typed(typed) if typed.is_empty() => {}
            ReplayedText::Typed(typed) => self.add_reported_message(&typed, id),
            ReplayedText::Interrupted => self.push_notice(STOPPED_NOTICE, false),
            ReplayedText::CompactionSummary => self.push_notice(COMPACTED_NOTICE, false),
        }
    }

    fn continues_reported_message(&self, id: &Option<String>) -> bool {
        let last = self.entries.len().checked_sub(1);
        self.reported_message
            .as_ref()
            .is_some_and(|(entry, reported)| Some(*entry) == last && reported == id)
    }

    fn add_reported_message(&mut self, text: &str, id: Option<String>) {
        if self.continues_reported_message(&id)
            && let Some(ThreadEntry::User { text: existing }) = self.entries.last_mut()
        {
            *existing = format!("{existing}{text}").into();
        } else {
            self.reported_message = Some((self.entries.len(), id));
            self.push_user_entry(text.to_string());
        }
    }

    /// Marks what still runs as cancelled: nothing will report its end. A
    /// tool the agent does report on afterwards shows what it says.
    pub(super) fn cancel_open_tools(&mut self) {
        self.stopped_on_restore.clear();
        self.entries.update_each(|entry| {
            if let ThreadEntry::Tool(tool) = entry {
                tool.cancel_if_open()
            } else {
                false
            }
        });
        self.changed_files_are_stale = true;
    }

    /// Marks what still runs of this turn as cancelled, leaving background work alone.
    pub(super) fn cancel_open_tools_of_turn(&mut self) {
        self.stopped_on_restore.clear();
        self.entries.update_each(|entry| match entry {
            ThreadEntry::Tool(tool) if !tool.background => tool.cancel_if_open(),
            _ => false,
        });
        self.changed_files_are_stale = true;
    }

    /// Whether Flint can stop the background work, which omp's `/jobs kill all` does.
    pub fn can_stop_background_work(&self) -> bool {
        self.harness == Harness::Omp
            && self.has_background_work()
            && !self.omp.in_terminal
            && self.turn.is_none()
            && self.loading.is_none()
            && self.connection.is_some()
            && self.session_id.is_some()
    }

    /// Stops the background work without ending the conversation.
    pub fn stop_background_work(&mut self, cx: &mut Context<Self>) {
        if !self.can_stop_background_work() {
            return;
        }
        let (Some(connection), Some(session_id)) = (
            self.connection.as_ref().map(Rc::downgrade),
            self.session_id.clone(),
        ) else {
            return;
        };
        let mut turn = RunningTurn::new(self.cost.as_ref(), MidTurnMessages::Wait);
        turn.silent = true;
        self.turn = Some(turn);
        self.sent_messages.push(SentMessage {
            text: "/jobs kill all".into(),
            entry: None,
        });
        self.settle_status(cx);
        self._turn = cx.spawn(async move |this, cx| {
            let result = match connection.upgrade() {
                Some(connection) => {
                    connection
                        .request::<_, Value>(
                            AGENT_METHOD_NAMES.session_prompt,
                            serde_json::json!({
                                "sessionId": session_id.0.as_ref(),
                                "prompt": [{"type": "text", "text": "/jobs kill all"}],
                            }),
                        )
                        .await
                }
                None => Err(anyhow::anyhow!("The agent stopped.")),
            };
            this.update(cx, |this, cx| {
                let was_stopped = this.turn.take().is_some_and(|turn| turn.is_stopping());
                this.sent_messages.clear();
                if !was_stopped {
                    match result {
                        Ok(_) => {
                            this.entries.update_each(|entry| match entry {
                                ThreadEntry::Tool(tool) if tool.background => tool.cancel_if_open(),
                                _ => false,
                            });
                            this.changed_files_are_stale = true;
                        }
                        Err(error) => {
                            if this.is_agent_gone() {
                                log::info!("the agent did not stop its background work: {error:#}");
                            } else {
                                this.push_notice(
                                    format!("Could not stop the background work: {error:#}"),
                                    true,
                                );
                            }
                        }
                    }
                }
                // The user asked for this silent turn to stop work, so its end is no news.
                this.last_turn_stopped = true;
                this.publish(cx);
                this.settle_status(cx);
                this.run_waiting_work(cx);
                cx.notify();
            })
            .log_err();
        });
    }

    fn stop_unfinished_tools(&mut self) {
        let mut stopped = HashSet::new();
        self.entries.update_each(|entry| {
            let ThreadEntry::Tool(tool) = entry else {
                return false;
            };
            let is_asked_for = self
                .permissions
                .iter()
                .any(|permission| permission.tool_call_id == tool.id);
            if tool.background && tool.status == ToolCallStatus::Completed {
                // It runs no longer, but how it ended isn't part of the conversation.
                tool.background = false;
                return true;
            }
            if is_asked_for || !tool.cancel_if_open() {
                return false;
            }
            stopped.insert(tool.id.clone());
            true
        });
        self.stopped_on_restore = stopped;
        self.stop_unfinished_subagents();
        let children = self.children.cancel_open_tools();
        self.note_child_updates(children);
        self.changed_files_are_stale = true;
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
            self.note_permission_update(&permission);
            self.cancel_permission(permission.request_id);
        }
        for elicitation in elicitations {
            self.note_elicitation_update(&elicitation);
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
        let permission = self
            .permissions
            .iter()
            .position(|permission| permission.request_id == *request_id)
            .map(|index| self.permissions.remove(index));
        let elicitation = self
            .elicitations
            .iter()
            .position(|elicitation| elicitation.request_id == *request_id)
            .map(|index| self.elicitations.remove(index));
        if permission.is_none() && elicitation.is_none() {
            return;
        }
        if let Some(permission) = permission {
            self.note_permission_update(&permission);
        }
        if let Some(elicitation) = elicitation {
            self.note_elicitation_update(&elicitation);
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
    /// agent. Queued messages stay until the user sends one.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.queue.pause();
        if self.harness == Harness::Omp {
            self.pause_omp_loop();
            self.omp.extension.deferred.clear();
        }
        self.pending_images.clear();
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
        if self.turn.is_none() && self.status == ThreadStatus::Starting {
            self.stop_signing_in(cx);
            return;
        }
        self.stop_turn(cx);
        self.publish(cx);
    }

    /// Tells the agent to end the running turn, and everything it asks.
    pub(super) fn stop_turn(&mut self, cx: &mut Context<Self>) {
        if let Some(turn) = &self.turn {
            match turn.stop {
                StopRequest::None => {}
                StopRequest::Asked { .. } => {
                    self.send_held_cancel();
                    return;
                }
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
        self.flush_streamed_text(cx);
        self.turn_down_requests(|_, _| true);
        if self.holds_cancel() {
            let held_cancel = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(KIRO_CANCEL_HOLD).await;
                this.update(cx, |this, _| this.send_held_cancel()).ok();
            });
            if let Some(turn) = &mut self.turn {
                turn.held_cancel = Some(held_cancel);
            }
        } else {
            send_cancel(&connection, session_id);
        }
        self.cancel_open_tools_of_turn();
        let children = self.children.cancel_open_tools();
        self.note_child_updates(children);
        if let Some(turn) = &mut self.turn {
            if let Some(work) = &mut turn.unprompted {
                work.last_heard = cx.background_executor().now();
            }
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
        cx.notify();
    }

    /// Kiro can drop a cancel that comes right after the prompt, and then runs
    /// the turn to its end.
    fn holds_cancel(&self) -> bool {
        self.kiro
            .as_ref()
            .is_some_and(super::kiro::KiroState::tells_turn_start)
            && self
                .turn
                .as_ref()
                .is_some_and(|turn| turn.message.is_some() && !turn.has_started)
    }

    fn send_held_cancel(&mut self) {
        let is_held = self
            .turn
            .as_mut()
            .is_some_and(|turn| turn.held_cancel.take().is_some());
        if is_held
            && let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id)
        {
            send_cancel(connection, session_id.clone());
        }
    }

    /// Notes that Kiro works on the prompt, which it says itself or shows with
    /// what only a running prompt makes.
    pub(super) fn note_turn_start(&mut self, update: &schema::SessionUpdate) {
        if self.kiro.is_none() {
            return;
        }
        let is_sign = match update {
            schema::SessionUpdate::AgentMessageChunk(_)
            | schema::SessionUpdate::AgentThoughtChunk(_)
            | schema::SessionUpdate::ToolCall(_)
            | schema::SessionUpdate::ToolCallUpdate(_)
            | schema::SessionUpdate::Plan(_) => true,
            schema::SessionUpdate::SessionInfoUpdate(update) => {
                update
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.get("kiro"))
                    .and_then(|kiro| kiro.get("kind"))
                    .and_then(serde_json::Value::as_str)
                    == Some("turn_start")
            }
            _ => false,
        };
        if is_sign && let Some(turn) = &mut self.turn {
            turn.has_started = true;
            self.send_held_cancel();
        }
    }

    /// Ends the agent's process, keeping the session to load again later.
    fn end_agent(&mut self, cx: &mut Context<Self>) {
        self.connection = None;
        self._turn = Task::ready(());
        self._events = Task::ready(());
        self._quota_fetch = Task::ready(());
        self._quota_timer = Task::ready(());
        self.hibernated = false;
        self.close(ThreadStatus::Closed(STOPPED.into()), cx);
    }

    /// Whether the user ended the agent.
    pub fn was_stopped(&self) -> bool {
        matches!(&self.status, ThreadStatus::Closed(reason) if reason.as_ref() == STOPPED)
    }

    /// Ends everything that waited on the agent.
    pub(super) fn close(&mut self, status: ThreadStatus, cx: &mut Context<Self>) {
        let was_reattaching = std::mem::take(&mut self.reattaching);
        self.hibernated = false;
        match self.loading.take() {
            Some(Loading::Switch(previous) | Loading::Reload(previous)) => {
                self.return_to(*previous, cx);
            }
            Some(Loading::Restored) if !was_reattaching => {
                self.session_id = None;
                drop(self.reset_transcript());
            }
            Some(Loading::Restored | Loading::First | Loading::Fork) | None => {}
        }
        self.loading_id += 1;
        let was_working = self.turn.as_ref().is_some_and(|turn| !turn.is_stopping());
        let had_lost_prompt = self.lost_prompt.take().is_some();
        self.cut_off_at = if was_working {
            self.sent_messages.first().and_then(|sent| sent.entry)
        } else if had_lost_prompt || self.opening_prompt.is_some() {
            self.last_user_entry()
        } else {
            self.cut_off_at
        };
        if let Some(turn) = self.turn.take() {
            turn.generation.finish(None, &mut self.entries);
        }
        self.show_held_kiro_text(cx);
        self.sent_messages.clear();
        self.effort_raise = None;
        self.pending_choices.clear();
        self.flush_streamed_text(cx);
        self.end_thoughts();
        self.cancel_open_tools();
        let children = self.children.stop_all();
        self.note_child_updates(children);
        for permission in std::mem::take(&mut self.permissions) {
            self.note_permission_update(&permission);
        }
        for elicitation in std::mem::take(&mut self.elicitations) {
            self.note_elicitation_update(&elicitation);
        }
        self.opening_prompt = None;
        self.queue.pause_for_agent();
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
        let was_reattaching = std::mem::replace(&mut self.reattaching, false);
        self.loading_id += 1;
        // Asked again, as the other agent may have got work while this one loaded the session.
        let end = match (&loading, self.session_id.clone(), end) {
            (Loading::Switch(_), Some(session_id), LoadingEnd::Opened)
                if self.shows_running_session(&session_id.0, cx) =>
            {
                if self.features.close {
                    self.close_session(session_id, cx);
                }
                LoadingEnd::Failed("Another agent went on in that conversation.".into())
            }
            (_, _, end) => end,
        };
        let succeeded = matches!(end, LoadingEnd::Opened);
        let replayed = matches!(
            &loading,
            Loading::Restored | Loading::Switch(_) | Loading::Reload(_)
        );
        let change = match &loading {
            Loading::First | Loading::Restored => Some(SessionChange::Started),
            Loading::Fork => Some(SessionChange::Switched),
            Loading::Switch(previous) => Some(previous.change),
            Loading::Reload(_) => None,
        };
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
                    let mut waiting = previous.queue;
                    if let Some(message) = previous.opening_prompt {
                        waiting.push_front(message);
                    }
                    // What waited goes along to a cleared conversation, but not into
                    // another one.
                    if !self.session_is_new {
                        self.left_messages = waiting.into_messages();
                    } else if !waiting.is_empty() {
                        let user_goes_on = !self.queue.is_empty();
                        self.queue.put_back(waiting);
                        if !user_goes_on {
                            self.queue.pause();
                        }
                    }
                }
                None
            }
        };
        if succeeded {
            self.cut_off_at = None;
        }
        if succeeded
            && let Some(change) = change
            && let Some(session_id) = &self.session_id
        {
            cx.emit(ThreadEvent::SessionChanged {
                session_id: session_id.0.to_string().into(),
                change,
            });
        }
        if succeeded && replayed {
            self.show_held_kiro_text(cx);
        }
        self.flush_streamed_text(cx);
        if !was_reattaching {
            if succeeded && replayed {
                self.name_after_first_message(cx);
                let children = self.children.forget_times();
                self.note_child_updates(children);
                self.stop_unfinished_tools();
            }
            self.end_thoughts_for(replayed);
            self.leave_stored_tail();
        }
        match &end {
            LoadingEnd::Opened => {}
            LoadingEnd::Failed(reason) => {
                if self.lost_prompt.is_none() {
                    self.push_notice(reason.clone(), true);
                }
            }
            LoadingEnd::Stopped => self.push_notice(STOPPED_NOTICE, false),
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
        if let Some(message) = self.lost_prompt.take() {
            self.send_lost_prompt(message, &end, cx);
        }
        self.run_waiting_work(cx);
        if self.status == settled {
            cx.emit(ThreadEvent::StatusChanged);
        }
        if was_reattaching {
            self.publish(cx);
        }
        cx.notify();
    }

    fn return_to(&mut self, previous: PreviousSession, cx: &mut Context<Self>) {
        self.session_id = previous.id;
        self.title = previous.title;
        self.has_agent_title = previous.has_agent_title;
        self.options = previous.options;
        self.picked_model = previous.picked_model;
        self.cut_off_at = previous.cut_off_at;
        self.options_have_changed = true;
        self.pending_choices.clear();
        self.restore_transcript(previous.transcript);
        self.flush_streamed_text(cx);
        self.queue.put_back(previous.queue);
        self.opening_prompt = previous.opening_prompt;
        self.session_is_new = previous.session_is_new;
        self.cost = previous.cost;
        self.credits = previous.credits;
        cx.emit(ThreadEvent::TitleChanged);
    }
}
