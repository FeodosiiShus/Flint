//! What the terminal's `/resume`, `/clear` and sign-in do, over ACP: past
//! sessions come from `session/list` and are replayed by `session/load` (or
//! picked up by `session/resume`), a fresh conversation is a `session/new` on
//! the same connection, and a missing login is `authenticate`.

use std::{path::PathBuf, rc::Rc};

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES};
use anyhow::{Context as _, Result};
use gpui::{Context, SharedString, Task};
use serde_json::{Value, json};
use util::ResultExt as _;

use super::{
    AgentThread, OptionCategory, SlashCommand, ThreadEvent, ThreadStatus, UNTITLED, legacy_models,
    thread_options,
};
use crate::harness::Harness;

/// How many pages of `session/list` the picker reads at most.
const MAX_LIST_PAGES: usize = 10;

/// The session methods an agent offers beyond the basic ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentFeatures {
    pub list: bool,
    pub load: bool,
    pub resume: bool,
    pub close: bool,
    pub auth_methods: Vec<SignIn>,
}

/// A way to sign the agent in, as its `initialize` lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct SignIn {
    pub id: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
    /// The command line a terminal method runs; such a method is not passed
    /// to `authenticate`.
    pub terminal_command: Option<SharedString>,
}

impl AgentFeatures {
    pub fn from_initialize(response: &schema::InitializeResponse) -> Self {
        let capabilities = &response.agent_capabilities;
        let sessions = &capabilities.session_capabilities;
        Self {
            list: sessions.list.is_some(),
            load: capabilities.load_session,
            resume: sessions.resume.is_some(),
            close: sessions.close.is_some(),
            auth_methods: response
                .auth_methods
                .iter()
                .filter_map(|method| match method {
                    schema::AuthMethod::Agent(method) => Some(SignIn {
                        id: method.id.0.to_string().into(),
                        name: method.name.clone().into(),
                        description: method.description.clone().map(Into::into),
                        terminal_command: None,
                    }),
                    schema::AuthMethod::Terminal(method) => Some(SignIn {
                        id: method.id.0.to_string().into(),
                        name: method.name.clone().into(),
                        description: method.description.clone().map(Into::into),
                        terminal_command: Some(terminal_command(method).into()),
                    }),
                    _ => None,
                })
                .collect(),
        }
    }
}

/// The command line a terminal sign-in runs. claude-agent-acp names its own
/// program in `_meta["terminal-auth"]`; otherwise only the arguments are
/// known, which go to the agent's program.
fn terminal_command(method: &schema::AuthMethodTerminal) -> String {
    let named = method
        .meta
        .as_ref()
        .and_then(|meta| meta.get("terminal-auth"))
        .and_then(|terminal| {
            let command = terminal.get("command")?.as_str()?;
            let arguments = terminal
                .get("args")?
                .as_array()?
                .iter()
                .map(|argument| argument.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()?;
            Some(
                std::iter::once(command.to_string())
                    .chain(arguments)
                    .collect::<Vec<_>>(),
            )
        });
    named
        .unwrap_or_else(|| method.args.clone())
        .iter()
        .map(|part| shell_quote(part))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `part` as a POSIX shell reads it back.
pub(crate) fn shell_quote(part: &str) -> String {
    let plain = !part.is_empty()
        && part
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-./=:@%+,".contains(character));
    if plain {
        part.to_string()
    } else {
        format!("'{}'", part.replace('\'', r"'\''"))
    }
}

/// A session the agent stored, which `/resume` can pick up.
#[derive(Debug, Clone, PartialEq)]
pub struct PastSession {
    pub id: SharedString,
    pub cwd: PathBuf,
    pub title: Option<SharedString>,
    pub updated_at: Option<SharedString>,
}

/// A terminal command the adapter leaves out, which Flint runs itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlintCommand {
    /// `/resume`: pick a past conversation.
    Resume,
    /// Claude Code's `/clear` and Codex's `/new`.
    NewConversation,
    /// `/diff`: what the session changed.
    ShowChanges,
    /// Claude Code's `/memory`, `/agents`, `/permissions` and `/hooks`,
    /// whose terminal screens edit these files.
    OpenFile(ClaudeFile),
}

/// The files Claude Code's settings screens edit, in the session's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeFile {
    /// `CLAUDE.md`, the project memory.
    Memory,
    /// `.claude/agents`, the project's subagents.
    Agents,
    /// `.claude/settings.json`, which holds permission rules and hooks.
    Settings,
}

impl ClaudeFile {
    pub fn path(self) -> &'static str {
        match self {
            Self::Memory => "CLAUDE.md",
            Self::Agents => ".claude/agents",
            Self::Settings => ".claude/settings.json",
        }
    }
}

/// Every Flint command: its name, what it does, and for which harnesses.
const FLINT_COMMANDS: &[(&str, &str, FlintCommand, &[Harness])] = &[
    (
        "clear",
        "Clear conversation history and start fresh",
        FlintCommand::NewConversation,
        &[Harness::ClaudeCode],
    ),
    (
        "new",
        "Start a new chat during a conversation",
        FlintCommand::NewConversation,
        &[Harness::Codex],
    ),
    (
        "resume",
        "Resume a past conversation",
        FlintCommand::Resume,
        &[Harness::ClaudeCode, Harness::Codex, Harness::Omp],
    ),
    (
        "diff",
        "Show the changes the session made",
        FlintCommand::ShowChanges,
        &[Harness::ClaudeCode, Harness::Codex, Harness::Omp],
    ),
    (
        "memory",
        "Edit the project memory, CLAUDE.md",
        FlintCommand::OpenFile(ClaudeFile::Memory),
        &[Harness::ClaudeCode],
    ),
    (
        "agents",
        "Manage the project's subagents in .claude/agents",
        FlintCommand::OpenFile(ClaudeFile::Agents),
        &[Harness::ClaudeCode],
    ),
    (
        "permissions",
        "Edit permission rules in .claude/settings.json",
        FlintCommand::OpenFile(ClaudeFile::Settings),
        &[Harness::ClaudeCode],
    ),
    (
        "hooks",
        "Edit hooks in .claude/settings.json",
        FlintCommand::OpenFile(ClaudeFile::Settings),
        &[Harness::ClaudeCode],
    ),
];

impl AgentThread {
    /// The terminal's commands that the agent does not list itself:
    /// claude-agent-acp hides `/clear` and the screens of the terminal UI,
    /// and neither adapter has `/resume` or `/diff`.
    fn flint_command_table(
        &self,
    ) -> impl Iterator<Item = (&'static str, &'static str, FlintCommand)> {
        FLINT_COMMANDS
            .iter()
            .filter(|(_, _, command, harnesses)| {
                harnesses.contains(&self.harness)
                    && (*command != FlintCommand::Resume || self.can_resume())
            })
            .filter(|(name, ..)| {
                !self
                    .agent_commands
                    .iter()
                    .any(|command| command.name == *name)
            })
            .map(|(name, description, command, _)| (*name, *description, *command))
    }

    pub(super) fn flint_commands(&self) -> Vec<SlashCommand> {
        self.flint_command_table()
            .map(|(name, description, _)| SlashCommand {
                name: name.into(),
                description: description.into(),
                hint: None,
            })
            .collect()
    }

    /// The Flint command `text` runs, when it is only that command.
    pub fn flint_command(&self, text: &str) -> Option<FlintCommand> {
        let name = text.trim().strip_prefix('/')?;
        if name.contains(char::is_whitespace) {
            return None;
        }
        self.flint_command_table()
            .find(|(command_name, ..)| *command_name == name)
            .map(|(_, _, command)| command)
    }

    /// Whether the agent can list its stored sessions and pick one up.
    pub fn can_resume(&self) -> bool {
        self.features.list && (self.features.load || self.features.resume)
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_ref().map(|id| id.0.as_ref())
    }

    /// The sessions the agent stored for this folder, newest first as the
    /// agent lists them, without the one shown now.
    pub fn list_sessions(&self, cx: &mut Context<Self>) -> Task<Result<Vec<PastSession>>> {
        let Some(connection) = self.connection.as_ref().map(Rc::downgrade) else {
            return Task::ready(Ok(Vec::new()));
        };
        if !self.features.list {
            return Task::ready(Ok(Vec::new()));
        }
        let directory = self.directory.clone();
        let current = self.session_id.clone();
        cx.spawn(async move |_, _| {
            let mut sessions = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..MAX_LIST_PAGES {
                // Whoever asked may drop or detach the task, so it holds the
                // connection only while sending each page's request.
                let response = connection
                    .upgrade()
                    .context("The agent stopped.")?
                    .request::<_, schema::ListSessionsResponse>(
                    AGENT_METHOD_NAMES.session_list,
                    schema::ListSessionsRequest::new()
                        .cwd(directory.clone())
                        .cursor(cursor.clone()),
                );
                let response = response.await?;
                sessions.extend(
                    response
                        .sessions
                        .into_iter()
                        .filter(|session| Some(&session.session_id) != current.as_ref())
                        .map(|session| PastSession {
                            id: session.session_id.0.to_string().into(),
                            cwd: session.cwd,
                            title: session
                                .title
                                .map(|title| title.trim().to_string())
                                .filter(|title| !title.is_empty())
                                .map(Into::into),
                            updated_at: session.updated_at.map(Into::into),
                        }),
                );
                match response.next_cursor {
                    Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                    _ => break,
                }
            }
            Ok(sessions)
        })
    }

    /// Shows `session` instead of the current one: the agent replays its
    /// history into the transcript, the way `/resume` does in the terminal.
    pub fn resume_session(&mut self, session: PastSession, cx: &mut Context<Self>) {
        self.resume_session_inner(session, ResumeReason::Switch, cx);
    }

    pub(in crate::thread) fn resume_forked_session(
        &mut self,
        session: PastSession,
        cx: &mut Context<Self>,
    ) {
        self.resume_session_inner(session, ResumeReason::Fork, cx);
    }

    pub(in crate::thread) fn resume_session_picking_up_terminal(
        &mut self,
        session: PastSession,
        cx: &mut Context<Self>,
    ) {
        self.resume_session_inner(session, ResumeReason::PickUpTerminal, cx);
    }

    fn resume_session_inner(
        &mut self,
        session: PastSession,
        reason: ResumeReason,
        cx: &mut Context<Self>,
    ) {
        if self.status.is_running() || !self.can_resume() {
            return;
        }
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let previous_id = self.session_id.clone();
        let previous_cost = self.cost.take();
        let previous_credits = self.credits.take();
        let carried_messages = match reason {
            ResumeReason::Fork => std::mem::take(&mut self.queued_messages),
            ResumeReason::Switch | ResumeReason::PickUpTerminal => Vec::new(),
        };
        let previous = self.reset_transcript();
        let previous_title = (self.title.clone(), self.has_agent_title);
        let session_id = schema::SessionId::new(session.id.to_string());
        self.session_id = Some(session_id.clone());
        self.title = session.title.clone().unwrap_or_else(|| UNTITLED.into());
        self.has_agent_title = session.title.is_some();
        self.status = ThreadStatus::Starting;
        cx.emit(ThreadEvent::TitleChanged);
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        let directory = session.cwd;
        let load = self.features.load;
        let close = self.features.close;
        self._turn = cx.spawn(async move |this, cx| {
            let response = if load {
                connection
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.session_load,
                        schema::LoadSessionRequest::new(session_id.clone(), directory),
                    )
                    .await
            } else {
                connection
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.session_resume,
                        schema::ResumeSessionRequest::new(session_id.clone(), directory),
                    )
                    .await
            };
            this.update(cx, |this, cx| {
                let mut resumed = false;
                match response.and_then(|raw| {
                    let config_options = raw
                        .get("configOptions")
                        .cloned()
                        .map(serde_json::from_value::<Vec<schema::SessionConfigOption>>)
                        .transpose()
                        .context("reading the session's options")?;
                    let modes = raw
                        .get("modes")
                        .cloned()
                        .map(serde_json::from_value::<schema::SessionModeState>)
                        .transpose()
                        .context("reading the session's modes")?;
                    anyhow::Ok((config_options, modes, raw))
                }) {
                    Ok((config_options, modes, raw)) => {
                        resumed = true;
                        this.adopt_options(config_options.as_deref(), modes.as_ref(), &raw);
                        if reason == ResumeReason::PickUpTerminal {
                            this.omp.in_terminal = false;
                        }
                        if close
                            && let Some(previous_id) = previous_id
                            && previous_id != session_id
                        {
                            this.close_session(previous_id, cx);
                        }
                    }
                    Err(error) => {
                        this.session_id = previous_id;
                        this.restore_transcript(previous);
                        this.cost = previous_cost;
                        this.credits = previous_credits;
                        (this.title, this.has_agent_title) = previous_title;
                        cx.emit(ThreadEvent::TitleChanged);
                        this.push_notice(format!("Could not resume the session: {error:#}"), true);
                    }
                }
                this.end_thoughts();
                this.status = ThreadStatus::Idle;
                cx.emit(ThreadEvent::StatusChanged);
                this.finish_kiro_switch(resumed, cx);
                this.requeue(carried_messages);
                this.run_queued_messages(cx);
                if reason == ResumeReason::PickUpTerminal && resumed {
                    this.arm_schedule(cx);
                }
                cx.notify();
            })
            .log_err();
        });
    }

    /// Starts a fresh conversation with the same agent, as `/clear` and
    /// Codex's `/new` do in the terminal.
    pub fn new_conversation(&mut self, cx: &mut Context<Self>) {
        if self.status.is_running() {
            // Typed as a command, it would otherwise vanish without a word.
            self.push_notice(
                "Stop the running turn before starting a new conversation.",
                false,
            );
            cx.notify();
            return;
        }
        let Some(connection) = self.connection.clone() else {
            return;
        };
        // Kiro starts the new session with the agent, model and effort the old one ran.
        let new_session_meta = self.kiro_new_session_meta();
        let previous_id = self.session_id.take();
        let previous_cost = self.cost.take();
        let previous_credits = self.credits.take();
        // The terminal keeps the model, effort and mode across `/clear`. The model
        // goes first, since it decides which of the others are offered.
        let mut previous_choices = self
            .options
            .iter()
            .map(|option| (option.category, option.id.clone(), option.current.clone()))
            .collect::<Vec<_>>();
        previous_choices.sort_by_key(|(category, ..)| *category != OptionCategory::Model);
        let previous = self.reset_transcript();
        let previous_title = (self.title.clone(), self.has_agent_title);
        self.title = UNTITLED.into();
        self.has_agent_title = false;
        self.status = ThreadStatus::Starting;
        cx.emit(ThreadEvent::TitleChanged);
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        let directory = self.directory.clone();
        let close = self.features.close;
        self._turn = cx.spawn(async move |this, cx| {
            let response = connection
                .request::<_, Value>(
                    AGENT_METHOD_NAMES.session_new,
                    schema::NewSessionRequest::new(directory).meta(new_session_meta),
                )
                .await
                .and_then(|raw| {
                    let session: schema::NewSessionResponse =
                        serde_json::from_value(raw.clone())
                            .context("reading the session/new response")?;
                    anyhow::Ok((session, raw))
                });
            let started = this.update(cx, |this, cx| {
                let started = response.is_ok();
                match response {
                    Ok((session, raw)) => {
                        this.session_id = Some(session.session_id);
                        this.adopt_options(
                            session.config_options.as_deref(),
                            session.modes.as_ref(),
                            &raw,
                        );
                        if close && let Some(previous_id) = previous_id {
                            this.close_session(previous_id, cx);
                        }
                    }
                    Err(error) => {
                        // The agent goes on with the old session, so the
                        // transcript shows it again.
                        this.session_id = previous_id;
                        this.restore_transcript(previous);
                        this.cost = previous_cost;
                        this.credits = previous_credits;
                        (this.title, this.has_agent_title) = previous_title;
                        cx.emit(ThreadEvent::TitleChanged);
                        this.push_notice(
                            format!("Could not start a new conversation: {error:#}"),
                            true,
                        );
                    }
                }
                started
            });
            let Some(started) = started.log_err() else {
                return;
            };
            if started {
                // Still `Starting`, so that messages wait for the choices to apply.
                for (_, option_id, value) in previous_choices {
                    let request = this.update(cx, |this, cx| {
                        this.choice_request(option_id, value, "keeping the choice", cx)
                    });
                    let Some(request) = request.log_err() else {
                        return;
                    };
                    if let Some(request) = request {
                        request.await;
                    }
                }
            }
            this.update(cx, |this, cx| {
                this.status = ThreadStatus::Idle;
                cx.emit(ThreadEvent::StatusChanged);
                this.finish_kiro_switch(started, cx);
                this.run_queued_messages(cx);
                cx.notify();
            })
            .log_err();
        });
    }

    /// Signs the agent in with `method`, then starts the session that failed
    /// for want of a login.
    pub fn sign_in(&mut self, method: SharedString, cx: &mut Context<Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.session_id.is_some() || self.status == ThreadStatus::Starting {
            return;
        }
        // A terminal sign-in ran in the terminal: the agent takes no
        // `authenticate` for it, and finds the login when the session starts.
        let in_terminal = self
            .features
            .auth_methods
            .iter()
            .any(|sign_in| sign_in.id == method && sign_in.terminal_command.is_some());
        self.status = ThreadStatus::Starting;
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
        let directory = self.directory.clone();
        self._turn = cx.spawn(async move |this, cx| {
            let response = async {
                if !in_terminal {
                    connection
                        .request::<_, Value>(
                            AGENT_METHOD_NAMES.authenticate,
                            json!({"methodId": method.as_ref()}),
                        )
                        .await?;
                }
                let raw: Value = connection
                    .request(
                        AGENT_METHOD_NAMES.session_new,
                        schema::NewSessionRequest::new(directory),
                    )
                    .await?;
                let session: schema::NewSessionResponse = serde_json::from_value(raw.clone())
                    .context("reading the session/new response")?;
                anyhow::Ok((session, raw))
            }
            .await;
            let startup_requests = this.update(cx, |this, cx| match response {
                Ok((session, raw)) => {
                    this.session_id = Some(session.session_id);
                    this.adopt_options(
                        session.config_options.as_deref(),
                        session.modes.as_ref(),
                        &raw,
                    );
                    this.status = ThreadStatus::Idle;
                    cx.emit(ThreadEvent::StatusChanged);
                    this.watch_quota(cx);
                    this.start_kiro_checkpoints(cx);
                    let model_request = this
                        .startup_model
                        .clone()
                        .and_then(|model| this.model_request(&model, cx));
                    let mode_request = this.auto_approval_request(cx);
                    cx.notify();
                    (model_request, mode_request)
                }
                Err(error) => {
                    this.status =
                        ThreadStatus::Failed(format!("{SIGN_IN_FAILED}: {error:#}").into());
                    cx.emit(ThreadEvent::StatusChanged);
                    cx.notify();
                    (None, None)
                }
            });
            let Ok((model_request, mode_request)) = startup_requests else {
                return;
            };
            if let Some(task) = model_request {
                task.await;
            }
            if let Some(task) = mode_request {
                task.await;
            }
            this.update(cx, |this, cx| this.run_queued_messages(cx))
                .log_err();
        });
    }

    /// Whether the session failed because the agent is not signed in, and
    /// the agent offers a way to sign in.
    pub fn needs_sign_in(&self) -> bool {
        let ThreadStatus::Failed(reason) = &self.status else {
            return false;
        };
        self.session_id.is_none()
            && self.connection.is_some()
            && !self.features.auth_methods.is_empty()
            && is_auth_error(reason)
    }

    fn adopt_options(
        &mut self,
        config_options: Option<&[schema::SessionConfigOption]>,
        modes: Option<&schema::SessionModeState>,
        raw: &Value,
    ) {
        self.options = thread_options(config_options.unwrap_or_default(), modes);
        if self.option(OptionCategory::Model).is_none()
            && let Some(models) = legacy_models(raw)
        {
            self.options.push(models);
        }
        self.decorate_kiro_options(config_options.unwrap_or_default());
    }

    fn close_session(&self, session_id: schema::SessionId, cx: &mut Context<Self>) {
        let Some(connection) = &self.connection else {
            return;
        };
        let response = connection.request::<_, Value>(
            AGENT_METHOD_NAMES.session_close,
            json!({"sessionId": session_id.0.as_ref()}),
        );
        // Detached: the session is gone from view either way, and a failure
        // only leaves it idle in the agent. The answer it waits for does not
        // hold the connection, which goes with the thread.
        cx.spawn(async move |_, _| {
            response.await.log_err();
        })
        .detach();
    }

    /// Empties what the transcript shows for a session, returning its
    /// entries.
    pub(in crate::thread) fn reset_transcript(&mut self) -> super::TranscriptState {
        let kiro = self.kiro.as_ref().map(|kiro| kiro.session_snapshot());
        self.reset_kiro_session();
        super::TranscriptState {
            entries: std::mem::take(&mut self.entries),
            plan: std::mem::take(&mut self.plan),
            permissions: std::mem::take(&mut self.permissions),
            elicitations: std::mem::take(&mut self.elicitations),
            children: std::mem::take(&mut self.children),
            changed_files: std::mem::take(&mut self.changed_files),
            context: self.context.take(),
            context_percent: self.context_percent.take(),
            last_turn: self.last_turn.take(),
            queued_messages: std::mem::take(&mut self.queued_messages),
            tool_indices: std::mem::take(&mut self.tool_indices),
            thoughts_may_be_open: std::mem::replace(&mut self.thoughts_may_be_open, false),
            unrendered_text: self.unrendered_text.take(),
            assistant_message_id: self.assistant_message_id.take(),
            turn_credits: self.turn_credits.take(),
            kiro,
        }
    }

    pub(in crate::thread) fn restore_transcript(&mut self, state: super::TranscriptState) {
        let queued_meanwhile = std::mem::replace(&mut self.queued_messages, state.queued_messages);
        self.entries = state.entries;
        self.plan = state.plan;
        self.permissions = state.permissions;
        self.elicitations = state.elicitations;
        self.children = state.children;
        self.changed_files = state.changed_files;
        self.context = state.context;
        self.context_percent = state.context_percent;
        self.last_turn = state.last_turn;
        self.tool_indices = state.tool_indices;
        self.thoughts_may_be_open = state.thoughts_may_be_open;
        self.unrendered_text = state.unrendered_text;
        self.assistant_message_id = state.assistant_message_id;
        self.turn_credits = state.turn_credits;
        if let (Some(kiro), Some(snapshot)) = (self.kiro.as_mut(), state.kiro) {
            kiro.restore_session(snapshot);
        }
        self.requeue(queued_meanwhile);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ResumeReason {
    Switch,
    PickUpTerminal,
    Fork,
}

/// Starts the reason a sign-in failed, so its buttons stay to try again.
const SIGN_IN_FAILED: &str = "Sign-in failed";

/// ACP's `auth_required` error, or the words agents use for it.
pub(crate) fn is_auth_error(reason: &str) -> bool {
    if reason.starts_with(SIGN_IN_FAILED) {
        return true;
    }
    let reason = reason.to_ascii_lowercase();
    reason.contains("auth_required")
        || reason.contains("authentication required")
        || reason.contains("not logged in")
        || reason.contains("(-32000)") && reason.contains("auth")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_errors_are_recognised() {
        assert!(is_auth_error(
            "session/new failed: Authentication required (-32000)"
        ));
        assert!(is_auth_error("Not logged in"));
        assert!(!is_auth_error(
            "session/new failed: no such folder (-32000)"
        ));
    }

    #[test]
    fn features_come_from_initialize() {
        let response: schema::InitializeResponse = serde_json::from_value(json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": true,
                "sessionCapabilities": {"list": {}, "resume": {}, "close": {}}
            },
            "authMethods": [
                {"id": "api-key", "name": "API Key", "description": "Use an API key"},
                {"id": "claude-ai-login", "name": "Claude Subscription", "type": "terminal",
                 "args": ["--cli", "auth", "login", "--claudeai"]}
            ]
        }))
        .unwrap();
        let features = AgentFeatures::from_initialize(&response);
        assert!(features.list && features.load && features.resume && features.close);
        assert_eq!(features.auth_methods.len(), 2);
        assert_eq!(features.auth_methods[0].terminal_command, None);
        assert_eq!(
            features.auth_methods[1].terminal_command.as_deref(),
            Some("--cli auth login --claudeai")
        );
    }

    #[test]
    fn claude_names_the_program_its_terminal_sign_in_runs() {
        let response: schema::InitializeResponse = serde_json::from_value(json!({
            "protocolVersion": 1,
            "authMethods": [
                {"id": "claude-ai-login", "name": "Claude Subscription", "type": "terminal",
                 "args": ["--cli", "auth", "login", "--claudeai"],
                 "_meta": {"terminal-auth": {
                    "command": "/Applications/My Node/node",
                    "args": ["/opt/claude-agent-acp/dist/index.js", "--cli", "auth", "login", "--claudeai"],
                    "label": "Claude Login"}}},
            ]
        }))
        .unwrap();
        let features = AgentFeatures::from_initialize(&response);
        assert_eq!(
            features.auth_methods[0].terminal_command.as_deref(),
            Some(
                "'/Applications/My Node/node' /opt/claude-agent-acp/dist/index.js --cli auth login --claudeai"
            )
        );
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }

    fn initialize(value: Value) -> AgentFeatures {
        AgentFeatures::from_initialize(&serde_json::from_value(value).unwrap())
    }

    #[test]
    fn an_agent_with_no_capabilities_offers_nothing() {
        assert_eq!(
            initialize(json!({"protocolVersion": 1})),
            AgentFeatures::default()
        );
    }

    #[test]
    fn each_session_capability_is_read_on_its_own() {
        let list = initialize(
            json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"list": {}}}}),
        );
        assert!(list.list && !list.load && !list.resume && !list.close);
        let load =
            initialize(json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}}));
        assert!(load.load && !load.list);
        let resume = initialize(
            json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"resume": {}}}}),
        );
        assert!(resume.resume && !resume.close);
        let close = initialize(
            json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"close": {}}}}),
        );
        assert!(close.close && !close.resume);
    }

    #[test]
    fn sign_ins_keep_their_order_names_and_descriptions() {
        let features = initialize(json!({"protocolVersion": 1, "authMethods": [
            {"id": "b", "name": "Second"},
            {"id": "a", "name": "First", "description": "Use a key"}
        ]}));
        assert_eq!(
            features
                .auth_methods
                .iter()
                .map(|method| (
                    method.id.as_ref(),
                    method.name.as_ref(),
                    method.description.as_deref()
                ))
                .collect::<Vec<_>>(),
            [("b", "Second", None), ("a", "First", Some("Use a key"))]
        );
    }

    fn terminal_sign_in(method: Value) -> Option<String> {
        initialize(json!({"protocolVersion": 1, "authMethods": [method]}))
            .auth_methods
            .first()
            .and_then(|method| method.terminal_command.as_ref().map(ToString::to_string))
    }

    #[test]
    fn a_terminal_sign_in_without_arguments_runs_nothing_more() {
        assert_eq!(
            terminal_sign_in(json!({"id": "t", "name": "T", "type": "terminal"})).as_deref(),
            Some("")
        );
    }

    #[test]
    fn terminal_sign_in_arguments_are_quoted() {
        assert_eq!(
            terminal_sign_in(json!({"id": "t", "name": "T", "type": "terminal", "args": ["login", "--name", "my name", ""]}))
                .as_deref(),
            Some("login --name 'my name' ''")
        );
    }

    #[test]
    fn a_malformed_terminal_auth_meta_falls_back_to_the_arguments() {
        for meta in [
            json!({"terminal-auth": {"args": ["x"]}}),
            json!({"terminal-auth": {"command": "node"}}),
            json!({"terminal-auth": {"command": "node", "args": "x"}}),
            json!({"terminal-auth": {"command": "node", "args": ["ok", 5]}}),
            json!({"terminal-auth": {"command": 5, "args": []}}),
            json!({"other": {"command": "node", "args": []}}),
        ] {
            assert_eq!(
                terminal_sign_in(json!({"id": "t", "name": "T", "type": "terminal", "args": ["login"], "_meta": meta})).as_deref(),
                Some("login"),
                "{meta}"
            );
        }
    }

    #[test]
    fn a_terminal_auth_meta_with_no_arguments_runs_its_command() {
        assert_eq!(
            terminal_sign_in(
                json!({"id": "t", "name": "T", "type": "terminal", "args": ["ignored"],
                "_meta": {"terminal-auth": {"command": "/bin/claude", "args": []}}})
            )
            .as_deref(),
            Some("/bin/claude")
        );
    }

    #[test]
    fn plain_shell_words_are_left_alone() {
        for word in [
            "login",
            "--flag=value",
            "/usr/local/bin/x",
            "a.b-c_d",
            "user@host:path",
            "50%",
            "a+b,c",
        ] {
            assert_eq!(shell_quote(word), word);
        }
    }

    #[test]
    fn other_shell_words_are_single_quoted() {
        let cases = [
            ("", "''"),
            ("two words", "'two words'"),
            ("$PATH", "'$PATH'"),
            ("a\"b", "'a\"b'"),
            ("''", r"''\'''\'''"),
            ("ж", "'ж'"),
            ("tab\there", "'tab\there'"),
            ("semi;colon", "'semi;colon'"),
        ];
        for (word, quoted) in cases {
            assert_eq!(shell_quote(word), quoted, "{word:?}");
        }
    }

    #[test]
    fn claude_files_live_in_the_session_folder() {
        assert_eq!(ClaudeFile::Memory.path(), "CLAUDE.md");
        assert_eq!(ClaudeFile::Agents.path(), ".claude/agents");
        assert_eq!(ClaudeFile::Settings.path(), ".claude/settings.json");
    }

    #[test]
    fn each_flint_command_is_named_once_per_harness() {
        for harness in Harness::ALL {
            let mut names = FLINT_COMMANDS
                .iter()
                .filter(|(_, _, _, harnesses)| harnesses.contains(&harness))
                .map(|(name, ..)| *name)
                .collect::<Vec<_>>();
            let count = names.len();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), count, "{harness:?}");
        }
    }

    #[test]
    fn flint_commands_are_bare_lowercase_names_with_descriptions() {
        for (name, description, _, harnesses) in FLINT_COMMANDS {
            assert!(!name.is_empty() && !name.starts_with('/'), "{name}");
            assert_eq!(name.to_lowercase(), *name);
            assert!(!description.is_empty(), "{name}");
            assert!(!harnesses.is_empty(), "{name}");
        }
    }

    #[test]
    fn omp_and_kiro_run_their_own_commands() {
        assert!(
            FLINT_COMMANDS
                .iter()
                .all(|(_, _, _, harnesses)| !harnesses.contains(&Harness::KiroCli))
        );
        let omp_commands = FLINT_COMMANDS
            .iter()
            .filter(|(_, _, _, harnesses)| harnesses.contains(&Harness::Omp))
            .map(|(name, ..)| *name)
            .collect::<Vec<_>>();
        assert_eq!(omp_commands, ["resume", "diff"]);
    }

    #[test]
    fn sign_in_failures_and_missing_logins_are_auth_errors() {
        for reason in [
            "Sign-in failed: anything",
            "auth_required",
            "AUTH_REQUIRED (-32000)",
            "Authentication Required",
            "you are NOT LOGGED IN",
            "session/new failed: please auth first (-32000)",
        ] {
            assert!(is_auth_error(reason), "{reason}");
        }
    }

    #[test]
    fn other_failures_are_not_auth_errors() {
        for reason in [
            "",
            "sign-in failed: lowercase is not the prefix",
            "session/new failed: no such folder (-32000)",
            "auth failed (-32603)",
            "The agent stopped.",
            "logged in",
        ] {
            assert!(!is_auth_error(reason), "{reason}");
        }
    }

    proptest::proptest! {
        #[test]
        fn quoted_words_split_back_as_shlex_reads_them(word in "[^\\x00]{0,40}") {
            proptest::prop_assert_eq!(shlex::split(&shell_quote(&word)), Some(vec![word]));
        }

        #[test]
        fn quoted_command_lines_split_back_into_their_words(
            words in proptest::collection::vec("[^\\x00]{0,12}", 1..6),
        ) {
            let line = words.iter().map(|word| shell_quote(word)).collect::<Vec<_>>().join(" ");
            proptest::prop_assert_eq!(shlex::split(&line), Some(words));
        }

        #[test]
        fn bare_words_hold_nothing_a_shell_would_read(word in "\\PC{0,20}") {
            if shell_quote(&word) == word {
                proptest::prop_assert!(!word.is_empty());
                proptest::prop_assert!(
                    !word.contains(|character: char| "|&;<>()$`\\\"' \t\n*?[]#~{}!^".contains(character)),
                    "{:?}", word
                );
                proptest::prop_assert!(word.is_ascii());
            }
        }
    }

    macro_rules! sess_ext_auth_error {
        ($name:ident, $reason:expr, $expected:expr) => {
            #[test]
            fn $name() {
                assert_eq!(is_auth_error($reason), $expected, "{:?}", $reason);
            }
        };
    }

    sess_ext_auth_error!(sess_ext_auth_prefix_bare, "Sign-in failed", true);
    sess_ext_auth_error!(sess_ext_auth_prefix_detail, "Sign-in failed: network", true);
    sess_ext_auth_error!(sess_ext_auth_snake_case, "auth_required", true);
    sess_ext_auth_error!(sess_ext_auth_upper_snake, "AUTH_REQUIRED", true);
    sess_ext_auth_error!(sess_ext_auth_sentence, "Authentication required", true);
    sess_ext_auth_error!(
        sess_ext_auth_sentence_lower,
        "authentication required now",
        true
    );
    sess_ext_auth_error!(sess_ext_auth_logged_out, "not logged in", true);
    sess_ext_auth_error!(
        sess_ext_auth_logged_out_upper,
        "you are NOT LOGGED IN",
        true
    );
    sess_ext_auth_error!(sess_ext_auth_code_with_auth, "(-32000) auth", true);
    sess_ext_auth_error!(
        sess_ext_auth_code_around_auth,
        "x (-32000) authentication y",
        true
    );
    sess_ext_auth_error!(
        sess_ext_auth_session_new_failed,
        "session/new failed: auth required (-32000)",
        true
    );
    sess_ext_auth_error!(sess_ext_auth_mixed_case, "Auth_Required", true);
    sess_ext_auth_error!(sess_ext_auth_empty, "", false);
    sess_ext_auth_error!(sess_ext_auth_prefix_lowercase, "sign-in failed: x", false);
    sess_ext_auth_error!(sess_ext_auth_other_code, "AUTH failed (-32603)", false);
    sess_ext_auth_error!(sess_ext_auth_bare_auth, "auth failed", false);
    sess_ext_auth_error!(sess_ext_auth_bare_code, "(-32000)", false);
    sess_ext_auth_error!(sess_ext_auth_partial_logged, "not logged", false);
    sess_ext_auth_error!(sess_ext_auth_logged_in, "logged in", false);
    sess_ext_auth_error!(
        sess_ext_auth_requires_authentication,
        "requires authentication",
        false
    );
    sess_ext_auth_error!(sess_ext_auth_code_quota, "(-32000) quota", false);
    sess_ext_auth_error!(sess_ext_auth_unclosed_code, "auth (-32000", false);

    macro_rules! sess_ext_quote {
        ($name:ident, $word:expr, $quoted:expr) => {
            #[test]
            fn $name() {
                assert_eq!(shell_quote($word), $quoted);
            }
        };
    }

    sess_ext_quote!(sess_ext_quote_plain, "login", "login");
    sess_ext_quote!(sess_ext_quote_flag, "--flag=value", "--flag=value");
    sess_ext_quote!(sess_ext_quote_path, "/usr/local/bin/x", "/usr/local/bin/x");
    sess_ext_quote!(sess_ext_quote_dots, "a.b-c_d", "a.b-c_d");
    sess_ext_quote!(
        sess_ext_quote_email_path,
        "user@host:path",
        "user@host:path"
    );
    sess_ext_quote!(sess_ext_quote_percent, "50%", "50%");
    sess_ext_quote!(sess_ext_quote_plus_comma, "a+b,c", "a+b,c");
    sess_ext_quote!(sess_ext_quote_equals, "a=b", "a=b");
    sess_ext_quote!(sess_ext_quote_empty, "", "''");
    sess_ext_quote!(sess_ext_quote_space, "two words", "'two words'");
    sess_ext_quote!(sess_ext_quote_dollar, "$PATH", "'$PATH'");
    sess_ext_quote!(sess_ext_quote_double_quote, "a\"b", "'a\"b'");
    sess_ext_quote!(sess_ext_quote_apostrophe, "it's", "'it'\\''s'");
    sess_ext_quote!(sess_ext_quote_two_apostrophes, "''", r"''\'''\'''");
    sess_ext_quote!(sess_ext_quote_cyrillic, "ж", "'ж'");
    sess_ext_quote!(sess_ext_quote_tab, "tab\there", "'tab\there'");
    sess_ext_quote!(sess_ext_quote_semicolon, "semi;colon", "'semi;colon'");
    sess_ext_quote!(sess_ext_quote_pipe, "a|b", "'a|b'");
    sess_ext_quote!(sess_ext_quote_ampersand, "a&b", "'a&b'");
    sess_ext_quote!(sess_ext_quote_star, "a*b", "'a*b'");
    sess_ext_quote!(sess_ext_quote_question, "a?b", "'a?b'");
    sess_ext_quote!(sess_ext_quote_brackets, "a[b]", "'a[b]'");
    sess_ext_quote!(sess_ext_quote_braces, "a{b}", "'a{b}'");
    sess_ext_quote!(sess_ext_quote_tilde, "a~b", "'a~b'");
    sess_ext_quote!(sess_ext_quote_hash, "a#b", "'a#b'");
    sess_ext_quote!(sess_ext_quote_bang, "a!b", "'a!b'");
    sess_ext_quote!(sess_ext_quote_caret, "a^b", "'a^b'");
    sess_ext_quote!(sess_ext_quote_newline, "a\nb", "'a\nb'");

    #[test]
    fn sess_ext_quoted_words_read_back_through_shlex() {
        for word in [
            "",
            "login",
            "two words",
            "it's",
            "''",
            "ж",
            "a\tb",
            "a|b;c&d",
            "$PATH",
            "a\nb",
            "C:\\Program Files\\x",
            "line \"quoted\"",
        ] {
            assert_eq!(
                shlex::split(&shell_quote(word)),
                Some(vec![word.to_string()]),
                "{word:?}"
            );
        }
    }

    macro_rules! sess_ext_claude_file {
        ($name:ident, $file:expr, $path:expr) => {
            #[test]
            fn $name() {
                assert_eq!($file.path(), $path);
            }
        };
    }

    sess_ext_claude_file!(sess_ext_file_memory, ClaudeFile::Memory, "CLAUDE.md");
    sess_ext_claude_file!(sess_ext_file_agents, ClaudeFile::Agents, ".claude/agents");
    sess_ext_claude_file!(
        sess_ext_file_settings,
        ClaudeFile::Settings,
        ".claude/settings.json"
    );

    #[test]
    fn sess_ext_features_default_has_nothing() {
        let features = AgentFeatures::default();
        assert!(!features.list);
        assert!(!features.load);
        assert!(!features.resume);
        assert!(!features.close);
        assert!(features.auth_methods.is_empty());
        assert_eq!(features, AgentFeatures::default());
    }

    #[test]
    fn sess_ext_features_load_alone() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {"loadSession": true}
        }));
        assert!(features.load);
        assert!(!features.list);
        assert!(!features.resume);
        assert!(!features.close);
    }

    #[test]
    fn sess_ext_features_load_false_with_session_capabilities() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": false,
                "sessionCapabilities": {"list": {}, "resume": {}, "close": {}}
            }
        }));
        assert!(!features.load);
        assert!(features.list);
        assert!(features.resume);
        assert!(features.close);
    }

    #[test]
    fn sess_ext_features_list_only() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"list": {}}}
        }));
        assert!(features.list);
        assert!(!features.load);
        assert!(!features.resume);
        assert!(!features.close);
    }

    #[test]
    fn sess_ext_features_resume_only() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"resume": {}}}
        }));
        assert!(features.resume);
        assert!(!features.list);
        assert!(!features.load);
        assert!(!features.close);
    }

    #[test]
    fn sess_ext_features_close_only() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "agentCapabilities": {"sessionCapabilities": {"close": {}}}
        }));
        assert!(features.close);
        assert!(!features.list);
        assert!(!features.load);
        assert!(!features.resume);
    }

    #[test]
    fn sess_ext_agent_auth_method_has_no_terminal_command() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "authMethods": [{"id": "key", "name": "API Key", "description": "Use a key"}]
        }));
        let method = &features.auth_methods[0];
        assert_eq!(method.id.as_ref(), "key");
        assert_eq!(method.name.as_ref(), "API Key");
        assert_eq!(method.description.as_deref(), Some("Use a key"));
        assert_eq!(method.terminal_command, None);
    }

    #[test]
    fn sess_ext_agent_auth_method_description_is_optional() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "authMethods": [{"id": "key", "name": "API Key"}]
        }));
        assert_eq!(features.auth_methods[0].description, None);
    }

    #[test]
    fn sess_ext_terminal_auth_method_keeps_description() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "authMethods": [{
                "id": "login", "name": "Login", "description": "Browser login",
                "type": "terminal", "args": ["auth"]
            }]
        }));
        let method = &features.auth_methods[0];
        assert_eq!(method.description.as_deref(), Some("Browser login"));
        assert_eq!(method.terminal_command.as_deref(), Some("auth"));
    }

    #[test]
    fn sess_ext_terminal_auth_meta_quotes_command_with_space() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": ["ignored"],
                "_meta": {"terminal-auth": {"command": "C:\\Program Files\\node.exe", "args": ["arg"]}}
            }))
            .as_deref(),
            Some(r"'C:\Program Files\node.exe' arg")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_quotes_all_arguments() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": [],
                "_meta": {"terminal-auth": {
                    "command": "/usr/bin/node",
                    "args": ["-e", "a b", "it's", ""]
                }}
            }))
            .as_deref(),
            Some("/usr/bin/node -e 'a b' 'it'\\''s' ''")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_handles_unicode_and_tabs() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "_meta": {"terminal-auth": {"command": "node", "args": ["папка", "a\tb"]}}
            }))
            .as_deref(),
            Some("node 'папка' 'a\tb'")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_empty_command_is_quoted() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": ["fallback"],
                "_meta": {"terminal-auth": {"command": "", "args": []}}
            }))
            .as_deref(),
            Some("''")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_single_command_has_no_arguments() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": ["fallback"],
                "_meta": {"terminal-auth": {"command": "node", "args": []}}
            }))
            .as_deref(),
            Some("node")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_with_null_args_falls_back() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": ["real", "arg"],
                "_meta": {"terminal-auth": {"command": "node", "args": null}}
            }))
            .as_deref(),
            Some("real arg")
        );
    }

    #[test]
    fn sess_ext_terminal_auth_meta_with_null_command_falls_back() {
        assert_eq!(
            terminal_sign_in(json!({
                "id": "t", "name": "T", "type": "terminal",
                "args": ["real"],
                "_meta": {"terminal-auth": {"command": null, "args": ["x"]}}
            }))
            .as_deref(),
            Some("real")
        );
    }

    #[test]
    fn sess_ext_auth_methods_keep_order_and_mix_kinds() {
        let features = initialize(json!({
            "protocolVersion": 1,
            "authMethods": [
                {"id": "agent", "name": "Agent"},
                {"id": "terminal", "name": "Terminal", "type": "terminal", "args": ["login"]},
                {"id": "agent2", "name": "Agent 2", "description": "D"}
            ]
        }));
        assert_eq!(
            features
                .auth_methods
                .iter()
                .map(|method| (method.id.as_ref(), method.terminal_command.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("agent", None),
                ("terminal", Some("login")),
                ("agent2", None)
            ]
        );
    }

    #[test]
    fn sess_ext_auth_methods_empty_list() {
        let features = initialize(json!({"protocolVersion": 1, "authMethods": []}));
        assert!(features.auth_methods.is_empty());
    }
}
