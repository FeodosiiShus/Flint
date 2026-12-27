//! What the terminal's `/resume`, `/clear` and sign-in do, over ACP: past
//! sessions come from `session/list` and are replayed by `session/load` (or
//! picked up by `session/resume`), a fresh conversation is a `session/new` on
//! the same connection, and a missing login is `authenticate`.
#![cfg_attr(
    dylint_lib = "lints",
    expect(file_too_long, reason = "at most 2698 lines")
)]

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use agent_client_protocol_schema::v1::{self as schema, AGENT_METHOD_NAMES};
use anyhow::{Context as _, Result, anyhow};
use futures::{
    FutureExt as _,
    channel::oneshot,
    future::{Either, LocalBoxFuture},
};
use gpui::{App, AsyncApp, Context, SharedString, Subscription, Task, TaskExt as _, WeakEntity};
use serde_json::{Value, json};
use util::ResultExt as _;

mod set_up_wait;

use super::{
    AgentThread, OptionCategory, OptionSource, SessionChange, SlashCommand, ThreadEntry,
    ThreadEvent, ThreadOption, ThreadStatus, TitleSource, UNTITLED, UserMessage, YOLO,
    activity::{Loading, LoadingEnd, PreviousSession},
    asking_value,
    kiro::commands::APPROVE_FOR_ME,
    legacy_models,
    message_queue::MessageQueue,
    offers_yolo, retry, thread_options, working_folder,
};
use crate::{
    acp::{self, AcpConnection, RpcError},
    harness::Harness,
    session_titles,
    thread_view::attachments::without_all_markers,
    usage::CommandRunner,
};

/// How many pages of `session/list` the picker reads at most.
const MAX_LIST_PAGES: usize = 10;
/// What a stored session says of [`YOLO`] beside the agent's own options.
const APPROVALS: &str = "flint_approvals";
const ASKS: &str = "ask";
const REVIEWED: &str = "review";
const INVALID_PARAMS: i64 = -32602;
const KIRO_RENAME_METHOD: &str = "_kiro/session/rename";
/// How long setting a session's options may hold up its first prompt.
const SET_UP_TIME: Duration = Duration::from_secs(20);
const MODE_NOT_SET: &str = "The access mode could not be set, so the message was not sent.";

/// A session the agent opened, with the options it runs.
pub(super) struct OpenedSession {
    id: schema::SessionId,
    config_options: Option<Vec<schema::SessionConfigOption>>,
    modes: Option<schema::SessionModeState>,
    /// The whole answer: Kiro's legacy `models` are not part of the typed one.
    raw: Value,
    granted_presets: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionOrigin {
    New,
    Stored,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChosenOption {
    pub option: SharedString,
    pub value: SharedString,
}

/// A choice made in one session, to make again in the next.
struct KeptChoice {
    option_id: SharedString,
    category: OptionCategory,
    value: SharedString,
}

/// Permissions of Kiro to ask for, the first list it takes. They are for the session alone. A
/// version that does not know a preset refuses the session.
type PresetChoices = &'static [&'static [&'static str]];

/// `approve-for-me` has a model decide what no rule settles. Kiro has it turned off in ACP
/// sessions so far (kirodotdev/Kiro#12757), so the other two let it do the ordinary work, and it
/// asks about the rest.
const KIRO_PRESETS: PresetChoices = &[
    &[APPROVE_FOR_ME, "edit-workspace", "read-only-shell"],
    &["edit-workspace", "read-only-shell"],
];
/// For a session in which `approve-for-me` took effect before.
const KIRO_REVIEWED_PRESETS: PresetChoices =
    &[&[APPROVE_FOR_ME], &["edit-workspace", "read-only-shell"]];

/// Asks for a session with the first of `presets` that the agent takes, or else without any, and
/// says which it took.
fn request_session(
    connection: &Rc<AcpConnection>,
    method: &'static str,
    params: serde_json::Result<Value>,
    presets: PresetChoices,
) -> impl Future<Output = Result<(Value, &'static [&'static str])>> + use<> {
    let mut attempts = presets.iter().copied().chain([&[][..]]);
    let send = move |connection: &AcpConnection, params: &Value, presets: &[&str]| {
        let mut params = params.clone();
        if !presets.is_empty() {
            params["_meta"]["kiro"]["policyPreset"] = json!(presets);
        }
        connection.request::<_, Value>(method, params).boxed_local()
    };
    // Sent now, so that the answer is waited for without the connection.
    let first = params.map(|params| {
        let presets = attempts.next().unwrap_or_default();
        (send(connection, &params, presets), params, presets)
    });
    let connection = Rc::downgrade(connection);
    async move {
        let (mut response, params, mut presets) = first?;
        loop {
            let error = match response.await {
                Ok(answer) => return Ok((answer, presets)),
                Err(error) => error,
            };
            let is_refused = error
                .downcast_ref::<RpcError>()
                .is_some_and(|error| error.code == INVALID_PARAMS);
            let (Some(next), Some(connection)) =
                (attempts.next().filter(|_| is_refused), connection.upgrade())
            else {
                return Err(error);
            };
            presets = next;
            response = send(&connection, &params, presets);
        }
    }
}

fn request_new_session(
    harness: Harness,
    shell_folder_file: Option<&Path>,
    connection: &Rc<AcpConnection>,
    directory: &Path,
    meta: Option<schema::Meta>,
    presets: PresetChoices,
) -> impl Future<Output = Result<OpenedSession>> + use<> {
    let response = request_session(
        connection,
        AGENT_METHOD_NAMES.session_new,
        serde_json::to_value(schema::NewSessionRequest::new(directory).meta(meta)).map(|params| {
            working_folder::ask_for_shell_folder(
                retry::ask_for_retries(harness, params),
                shell_folder_file,
            )
        }),
        presets,
    );
    async move {
        let (raw, granted_presets) = response.await?;
        let session: schema::NewSessionResponse =
            serde_json::from_value(raw.clone()).context("reading the session/new response")?;
        Ok(OpenedSession {
            id: session.session_id,
            config_options: session.config_options,
            modes: session.modes,
            raw,
            granted_presets,
        })
    }
}

/// `session/load`, which replays the session, or else `session/resume`. An agent that offers
/// neither, as Kiro without a login, gets the first.
fn request_stored_session(
    harness: Harness,
    shell_folder_file: Option<&Path>,
    connection: &Rc<AcpConnection>,
    features: &AgentFeatures,
    session: &PastSession,
    presets: PresetChoices,
) -> impl Future<Output = Result<OpenedSession>> + use<> {
    let id = schema::SessionId::new(session.id.to_string());
    let (method, params) = if features.load || !features.resume {
        (
            AGENT_METHOD_NAMES.session_load,
            serde_json::to_value(schema::LoadSessionRequest::new(
                id.clone(),
                session.cwd.clone(),
            )),
        )
    } else {
        (
            AGENT_METHOD_NAMES.session_resume,
            serde_json::to_value(schema::ResumeSessionRequest::new(
                id.clone(),
                session.cwd.clone(),
            )),
        )
    };
    let params = params.map(|params| {
        working_folder::ask_for_shell_folder(
            retry::ask_for_retries(harness, params),
            shell_folder_file,
        )
    });
    let response = request_session(connection, method, params, presets);
    async move {
        let (raw, granted_presets) = response.await?;
        let config_options = raw
            .get("configOptions")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .context("reading the session's options")?;
        let modes = raw
            .get("modes")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .context("reading the session's modes")?;
        Ok(OpenedSession {
            id,
            config_options,
            modes,
            raw,
            granted_presets,
        })
    }
}

/// `session/delete`. A session the agent no longer has is as good as deleted.
pub(super) fn request_delete(
    connection: &AcpConnection,
    session_id: &str,
) -> impl Future<Output = Result<()>> + use<> {
    let response = connection.request::<_, Value>(
        AGENT_METHOD_NAMES.session_delete,
        schema::DeleteSessionRequest::new(session_id.to_string()),
    );
    async move {
        match response.await {
            Ok(_) => Ok(()),
            Err(error) if acp::is_resource_not_found(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// The session methods an agent offers beyond the basic ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentFeatures {
    pub list: bool,
    pub load: bool,
    pub resume: bool,
    pub close: bool,
    pub delete: bool,
    pub rename: bool,
    /// Whether the agent tells the limits of the account it uses. `None` until
    /// it said what it can do.
    pub quota: Option<bool>,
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
            delete: sessions.delete.is_some(),
            rename: sessions.title.is_some(),
            quota: Some(capabilities.quota.is_some()),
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
        .map(|part| shell_quote(&crate::adapter_install::lasting_path(part)))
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
        &[Harness::ClaudeCode, Harness::Codex],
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
        if self.status.is_running() {
            self.push_notice(
                "Stop the running turn before resuming another conversation.",
                false,
            );
            cx.notify();
            return;
        }
        if !self.can_resume() || self.shows_running_session(&session.id, cx) {
            return;
        }
        self.load_session(session, false, SessionChange::Switched, cx);
    }

    /// Has `show` asked before this thread's agent goes on in another stored session. It shows
    /// the session where another agent works in it or holds unsent input, and says whether one
    /// does.
    pub fn set_show_running_session(&mut self, show: impl Fn(&str, &mut App) -> bool + 'static) {
        self.show_running_session = Some(Box::new(show));
    }

    /// Whether another agent keeps the stored session `session_id`, which shows then: two of
    /// them would write to the same conversation.
    pub(in crate::thread) fn shows_running_session(&self, session_id: &str, cx: &mut App) -> bool {
        self.show_running_session
            .as_ref()
            .is_some_and(|show| show(session_id, cx))
    }

    /// Shows a stored session, whatever the thread is busy with.
    pub(in crate::thread) fn load_session(
        &mut self,
        session: PastSession,
        picking_up_terminal: bool,
        change: SessionChange,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = &self.connection else {
            return;
        };
        let session_id = schema::SessionId::new(session.id.to_string());
        let request = request_stored_session(
            self.harness,
            self.shell_folder_file(),
            connection,
            &self.features,
            &session,
            self.permission_presets(),
        );
        let kept = self.choices_to_keep(SessionOrigin::Stored);
        let is_same = self.session_id.as_ref() == Some(&session_id);
        // The queue goes along to a copy of the conversation, which a fork
        // made, but not to another one.
        let keeps_queue = is_same || matches!(self.loading, Some(Loading::Fork));
        let previous = Box::new(self.leave_session(keeps_queue, change));
        let loading = if is_same {
            Loading::Reload(previous)
        } else {
            self.session_is_new = false;
            Loading::Switch(previous)
        };
        self.session_id = Some(session_id);
        self.title_source = if session.title.is_some() {
            TitleSource::Agent
        } else {
            TitleSource::FirstMessage
        };
        self.title = session.title.unwrap_or_else(|| UNTITLED.into());
        cx.emit(ThreadEvent::TitleChanged);
        self.open_session(
            loading,
            request,
            kept,
            "Could not resume the session",
            move |this, cx| {
                if picking_up_terminal {
                    this.omp.in_terminal = false;
                    this.arm_schedule(cx);
                }
            },
            cx,
        );
    }

    /// Loads the session of the running turn again, to send the turn's message once more. Claude
    /// Code's adapter outlives its CLI, and then knows none of the sessions it had.
    pub(super) fn load_lost_session(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(turn) = &self.turn else {
            return false;
        };
        if turn.resent || turn.is_stopping() || !(self.features.load || self.features.resume) {
            return false;
        }
        let (Some(message), Some(session)) = (turn.message.clone(), self.stored_session()) else {
            return false;
        };
        if let Some(turn) = self.turn.take() {
            turn.generation.finish();
        }
        self.sent_messages.clear();
        self.flush_streamed_text(cx);
        self.end_thoughts();
        self.restore_effort(cx);
        let title_source = self.title_source;
        self.load_session(session, false, SessionChange::Switched, cx);
        self.title_source = title_source;
        self.lost_prompt = Some(message);
        true
    }

    pub(super) fn send_lost_prompt(
        &mut self,
        message: UserMessage,
        end: &LoadingEnd,
        cx: &mut Context<Self>,
    ) {
        match end {
            LoadingEnd::Opened => {
                self.push_notice(
                    format!(
                        "{} had stopped. Flint loaded the session again and sent your message once more.",
                        self.harness.name()
                    ),
                    false,
                );
                self.start_turn(message, cx);
                if let Some(turn) = &mut self.turn {
                    turn.resent = true;
                }
            }
            LoadingEnd::Failed(reason) => {
                self.cut_off_at = self.last_user_entry();
                self.fail(reason.to_string(), cx);
            }
            LoadingEnd::Stopped => {}
        }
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
        let Some(connection) = &self.connection else {
            return;
        };
        // Kiro starts the new session with the agent, model and effort the old one ran.
        let request = request_new_session(
            self.harness,
            self.shell_folder_file(),
            connection,
            &self.directory,
            self.kiro_new_session_meta(),
            self.permission_presets(),
        );
        let kept = self.choices_to_keep(SessionOrigin::New);
        let previous = Box::new(self.leave_session(false, SessionChange::Switched));
        self.session_is_new = true;
        self.title = UNTITLED.into();
        self.title_source = TitleSource::FirstMessage;
        cx.emit(ThreadEvent::TitleChanged);
        self.open_session(
            Loading::Switch(previous),
            request,
            kept,
            "Could not start a new conversation",
            |_, _| {},
            cx,
        );
    }

    /// Empties the thread for another session.
    fn leave_session(&mut self, keeps_queue: bool, change: SessionChange) -> PreviousSession {
        self.lost_prompt = None;
        self.sent_model_command = None;
        self.title_asked = false;
        self._title = Task::ready(());
        PreviousSession {
            queue: if keeps_queue {
                MessageQueue::default()
            } else {
                self.queue.take()
            },
            opening_prompt: self.opening_prompt.take(),
            change,
            title: self.title.clone(),
            title_source: self.title_source,
            cost: self.cost.take(),
            credits: self.credits.take(),
            options: self.options.clone(),
            picked_model: self.picked_model.clone(),
            cut_off_at: self.cut_off_at.take(),
            transcript: self.reset_transcript(),
            id: self.session_id.take(),
            session_is_new: self.session_is_new,
        }
    }

    /// Waits for `request`, sets the session up with the choices to keep, and
    /// goes on in it. The agent goes on with the old session when there is no
    /// new one, so the transcript shows it again then.
    fn open_session(
        &mut self,
        loading: Loading,
        request: impl Future<Output = Result<OpenedSession>> + 'static,
        kept: Vec<KeptChoice>,
        failure: &'static str,
        on_open: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let loading = self.begin_loading(loading, cx);
        // Detached, so that a session that opens after the user stopped
        // waiting for it is closed again. It does not hold the connection.
        cx.spawn(async move |this, cx| {
            let opened = request.await;
            let opened_id = opened.as_ref().ok().map(|opened| opened.id.clone());
            let set_up = this.update(cx, |this, cx| {
                if this.loading_id != loading {
                    return None;
                }
                match opened {
                    Ok(opened) => {
                        this.adopt_session(opened);
                        on_open(this, cx);
                        Some(this.set_up_session(kept, false, cx))
                    }
                    Err(error) => {
                        this.finish_loading(
                            LoadingEnd::Failed(format!("{failure}: {error:#}").into()),
                            cx,
                        );
                        None
                    }
                }
            })?;
            if let Some(set_up) = set_up {
                set_up.await;
            }
            this.update(cx, |this, cx| {
                if this.loading_id == loading {
                    this.finish_loading(LoadingEnd::Opened, cx);
                } else if let Some(id) = opened_id
                    && this.features.close
                    && this.session_id.as_ref() != Some(&id)
                {
                    this.close_session(id, cx);
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn adopt_session(&mut self, opened: OpenedSession) {
        self.session_id = Some(opened.id);
        self.pending_choices.clear();
        self.note_kiro_permissions(opened.granted_presets, &opened.raw);
        self.adopt_options(
            opened.config_options.as_deref(),
            opened.modes.as_ref(),
            &opened.raw,
        );
        self.picked_model = self
            .option(OptionCategory::Model)
            .map(|option| option.current.clone());
    }

    /// The request that opens the thread's first session: the stored one it
    /// restores, or a new one.
    pub(super) fn request_first_session(
        &mut self,
        connection: &Rc<AcpConnection>,
        cx: &mut Context<Self>,
    ) -> LocalBoxFuture<'static, Result<OpenedSession>> {
        let presets = self.permission_presets();
        let Some(session) = self.restored_session.clone() else {
            return Box::pin(request_new_session(
                self.harness,
                self.shell_folder_file(),
                connection,
                &self.directory,
                None,
                presets,
            ));
        };
        if !self.may_open_stored_sessions() {
            return Box::pin(futures::future::ready(Err(anyhow!(
                "This agent cannot load earlier sessions."
            ))));
        }
        // Named already, since the agent replays the session before it
        // answers.
        self.session_id = Some(schema::SessionId::new(session.id.to_string()));
        cx.notify();
        Box::pin(request_stored_session(
            self.harness,
            self.shell_folder_file(),
            connection,
            &self.features,
            &session,
            presets,
        ))
    }

    fn permission_presets(&self) -> PresetChoices {
        match &self.kiro {
            Some(kiro) if kiro.approves_for_me => KIRO_REVIEWED_PRESETS,
            Some(_) => KIRO_PRESETS,
            None => &[],
        }
    }

    /// Whether the agent can go on in a session it stored. One nobody signed in to says it can do
    /// nothing, and says why once it is asked.
    fn may_open_stored_sessions(&self) -> bool {
        self.features.load || self.features.resume || !self.features.auth_methods.is_empty()
    }

    /// Goes on in the thread's first session once the agent also knows the
    /// options the user chose before it.
    pub(super) async fn enter_first_session(
        this: WeakEntity<Self>,
        opened: Result<OpenedSession>,
        describe: impl FnOnce(anyhow::Error) -> String,
        cx: &mut AsyncApp,
    ) {
        let set_up = this.update(cx, |this, cx| match opened {
            Ok(opened) => {
                this.adopt_session(opened);
                let options_to_come = this.options_are_to_come();
                let restored = std::mem::take(&mut this.options_to_restore)
                    .into_iter()
                    .filter_map(|chosen| {
                        let category = this
                            .options
                            .iter()
                            .find(|option| option.id == chosen.option)
                            .map(|option| option.category)
                            .or_else(|| options_to_come.then_some(OptionCategory::Other))?;
                        Some(KeptChoice {
                            option_id: chosen.option,
                            category,
                            value: chosen.value,
                        })
                    })
                    .collect();
                Some(this.set_up_session(restored, true, cx))
            }
            Err(error) => {
                if !this.reattaching {
                    this.session_id = None;
                    // What was replayed until then is replayed again by the next
                    // attempt.
                    if this.restored_session.is_some() {
                        drop(this.reset_transcript());
                    }
                }
                this.fail(describe(error), cx);
                None
            }
        });
        let Ok(Some(set_up)) = set_up else {
            return;
        };
        set_up.await;
        this.update(cx, |this, cx| {
            this.finish_loading(LoadingEnd::Opened, cx);
        })
        .ok();
    }

    /// Tells the agent what the user chose, one choice after the other: a
    /// model can change what the later ones offer. The first session gets the
    /// model picked for it. An agent that does not answer holds the session
    /// up no longer than [`SET_UP_TIME`].
    #[expect(clippy::too_many_lines, reason = "Has to be split")]
    fn set_up_session(
        &mut self,
        kept: Vec<KeptChoice>,
        is_first: bool,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        // A session that takes over how the last one asked for approval, on or
        // off, must not have that decided for it again.
        let keeps_approval = kept.iter().any(|choice| {
            choice.category == OptionCategory::Mode
                || choice.option_id == super::kiro::AUTOPILOT_OPTION
        });
        let is_restored = is_first && self.restored_session.is_some();
        let sets_approval = !is_restored && !keeps_approval && (is_first || !kept.is_empty());
        let startup_model = self.startup_model.clone().filter(|_| is_first);
        let startup_effort = self.startup_effort.clone().filter(|_| is_first);
        let startup_mode = self.startup_mode.clone().filter(|_| is_first);
        // The first message must not reach an agent that is not in the mode picked for it. omp
        // was started in the asking one.
        let holds_for_mode = sets_approval
            && startup_mode.as_ref().is_some_and(|mode| {
                self.harness != Harness::Omp || Some(mode.as_ref()) != asking_value(self.harness)
            });
        let session_id = self.session_id.clone();
        let offers = |option_id: &str| self.options.iter().any(|option| option.id == option_id);
        let options_to_come = self.options_are_to_come();
        let lacks_kept = options_to_come && kept.iter().any(|choice| !offers(&choice.option_id));
        let lacks_approval =
            options_to_come && sets_approval && !offers(super::kiro::AUTOPILOT_OPTION);
        let holds_for_options =
            is_first && options_to_come && (lacks_kept || lacks_approval && holds_for_mode);
        let holds_for_mode = Rc::new(Cell::new(holds_for_mode));
        let mode_is_missing = holds_for_mode.clone();
        // Kiro takes a model before it has loaded the list, and says nothing
        // when it turns out not to have it.
        let (early_model, startup_model) = if options_to_come {
            (startup_model, None)
        } else {
            (None, startup_model)
        };
        let (late_effort, startup_effort) = if options_to_come {
            (startup_effort, None)
        } else {
            (None, startup_effort)
        };
        let late_effort = late_effort.map(|effort| (effort, Self::options_arrival(cx)));
        if options_to_come {
            self.wait_for_kiro_models(early_model.clone(), cx);
        }
        let early_change = early_model.and_then(|model| {
            self.option_request(OptionSource::ConfigOption, "model".into(), model)
        });
        let arrival =
            (holds_for_options || lacks_kept || lacks_approval).then(|| Self::options_arrival(cx));
        let approval_option = arrival
            .is_some()
            .then(|| SharedString::from(super::kiro::AUTOPILOT_OPTION));
        let options_at_start = arrival.is_some().then(|| self.options.clone());
        cx.spawn(async move |this, cx| {
            let (done, finished) = oneshot::channel();
            let options_when_released = Rc::new(RefCell::new(options_at_start));
            let set_up_this = this.clone();
            let shown_options = options_when_released.clone();
            let set_up = cx.spawn(async move |cx| {
                let mut done = Some(done);
                let is_late = arrival.is_some();
                if let Some(change) = early_change {
                    let result = change.await;
                    set_up_this
                        .update(cx, |this, cx| {
                            if this.session_id != session_id {
                                return;
                            }
                            match result {
                                Ok(Some(options)) => this.replace_config_options(&options),
                                Ok(None) => {}
                                Err(error) => {
                                    this.push_notice(format!("choosing the model: {error:#}"), true)
                                }
                            }
                            cx.notify();
                        })
                        .ok();
                }
                if let Some((arrival, _observation)) = arrival {
                    if !holds_for_options
                        && let Some(done) = done.take()
                        && done.send(()).is_err()
                    {}
                    if arrival.await.is_err() {
                        return;
                    }
                }
                let may_choose = |this: &Self, option_id: Option<&SharedString>| {
                    let current = |options: &[ThreadOption]| {
                        options
                            .iter()
                            .find(|option| Some(&option.id) == option_id)
                            .map(|option| option.current.clone())
                    };
                    let shown_options = shown_options.borrow();
                    this.session_id == session_id
                        && shown_options.as_ref().is_none_or(|shown_options| {
                            option_id.is_some() && {
                                let shown = current(shown_options);
                                is_late && shown.is_none() || shown == current(&this.options)
                            }
                        })
                };
                let result: anyhow::Result<()> = async {
                    if let Some(model) = startup_model {
                        let change = set_up_this.update(cx, |this, cx| {
                            if this.session_id != session_id {
                                return None;
                            }
                            this.model_request(&model, cx)
                        })?;
                        if let Some(change) = change {
                            change.await;
                        }
                    }
                    if let Some(effort) = startup_effort {
                        let change = set_up_this.update(cx, |this, cx| {
                            if this.session_id != session_id {
                                return None;
                            }
                            this.effort_request(&effort, cx)
                        })?;
                        if let Some(change) = change {
                            change.await;
                        }
                    }
                    for choice in kept {
                        let change = set_up_this.update(cx, |this, cx| {
                            if !may_choose(this, Some(&choice.option_id)) {
                                return None;
                            }
                            this.keep_choice(choice, cx)
                        })?;
                        if let Some(change) = change {
                            change.await;
                        }
                    }
                    if sets_approval {
                        let change = set_up_this.update(cx, |this, cx| {
                            if !may_choose(this, approval_option.as_ref()) {
                                return None;
                            }
                            Some(this.startup_mode_request(startup_mode, cx))
                        })?;
                        // `None`: the user has chosen something else in the meantime.
                        if let Some(change) = change {
                            let is_set = match change {
                                Some(change) => change.await,
                                None => true,
                            };
                            set_up_this.update(cx, |this, cx| {
                                if this.session_id != session_id {
                                    return;
                                }
                                if is_set && !this.is_agent_gone() {
                                    this.startup_mode = None;
                                } else if mode_is_missing.get() {
                                    this.fail(MODE_NOT_SET.into(), cx);
                                }
                            })?;
                        }
                        mode_is_missing.set(false);
                    }
                    anyhow::Ok(())
                }
                .await;
                result.log_err();
                if let Some(done) = done.take()
                    && done.send(()).is_err()
                {}
                if let Some((effort, (arrival, _observation))) = late_effort
                    && arrival.await.is_ok()
                    && let Some(change) = set_up_this
                        .update(cx, |this, cx| {
                            if this.session_id != session_id {
                                return None;
                            }
                            this.effort_request(&effort, cx)
                        })
                        .log_err()
                        .flatten()
                {
                    change.await;
                }
            });
            set_up.detach();
            let timer = cx.background_executor().timer(SET_UP_TIME);
            let ended = futures::future::select(finished, timer).await;
            if matches!(ended, Either::Right(_)) {
                this.update(cx, |this, cx| {
                    if holds_for_mode.get() {
                        this.fail(MODE_NOT_SET.into(), cx);
                        return;
                    }
                    options_when_released
                        .borrow_mut()
                        .get_or_insert_with(|| this.options.clone());
                    this.push_notice(
                        "The agent did not confirm the session's options in time.",
                        true,
                    )
                })
                .ok();
            }
        })
    }

    fn options_are_to_come(&self) -> bool {
        self.kiro.is_some() && self.option(OptionCategory::Model).is_none()
    }

    /// Says so when Kiro's models do not come, or when `chosen` is not one of
    /// them: Kiro keeps both to itself.
    fn wait_for_kiro_models(&mut self, chosen: Option<SharedString>, cx: &mut Context<Self>) {
        let session_id = self.session_id.clone();
        let (arrival, observation) = Self::options_arrival(cx);
        let timeout = cx.background_executor().timer(super::kiro::MODELS_TIME);
        self._kiro_models_wait = cx.spawn(async move |this, cx| {
            let _observation = observation;
            futures::future::select(arrival, timeout).await;
            this.update(cx, |this, cx| {
                if this.session_id != session_id {
                    return;
                }
                let notice = match (this.option(OptionCategory::Model), chosen) {
                    (None, _) => super::kiro::MODELS_NOT_LOADED.to_string(),
                    (Some(option), Some(chosen))
                        if !option
                            .choices
                            .iter()
                            .any(|choice| choice.value == chosen || choice.name == chosen) =>
                    {
                        format!("Kiro CLI does not offer the model {chosen}. Choose another one.")
                    }
                    (Some(_), _) => return,
                };
                this.push_notice(notice, true);
                cx.notify();
            })
            .ok();
        });
    }

    fn options_arrival(cx: &mut Context<Self>) -> (oneshot::Receiver<()>, Subscription) {
        let (arrived, arrival) = oneshot::channel();
        let mut arrived = Some(arrived);
        let observation = cx.observe_self(move |this, _| {
            if !this.options_are_to_come()
                && let Some(arrived) = arrived.take()
                && arrived.send(()).is_err()
            {}
        });
        (arrival, observation)
    }

    pub fn chosen_options(&self) -> Vec<ChosenOption> {
        self.chosen(|_| true)
    }

    /// How the session asks for approval, for one that takes its place.
    pub fn chosen_approval(&self) -> Vec<ChosenOption> {
        self.chosen(|choice| {
            choice.category == OptionCategory::Mode
                || choice.option_id == super::kiro::AUTOPILOT_OPTION
        })
    }

    fn chosen(&self, is_wanted: impl Fn(&KeptChoice) -> bool) -> Vec<ChosenOption> {
        let approvals = self.options.iter().any(offers_yolo).then(|| ChosenOption {
            option: APPROVALS.into(),
            value: match &self.kiro {
                _ if self.approves_all_tools => YOLO,
                Some(kiro) if kiro.approves_for_me => REVIEWED,
                Some(_) | None => ASKS,
            }
            .into(),
        });
        self.choices_to_keep(SessionOrigin::Stored)
            .into_iter()
            .filter(is_wanted)
            .map(|choice| ChosenOption {
                option: choice.option_id,
                value: choice.value,
            })
            .chain(approvals)
            .collect()
    }

    pub fn restore_options(&mut self, mut options: Vec<ChosenOption>) {
        let approvals = options
            .iter()
            .position(|chosen| chosen.option == APPROVALS)
            .map(|index| options.remove(index));
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.approves_for_me = approvals
                .as_ref()
                .is_some_and(|approvals| approvals.value == REVIEWED);
        }
        if let Some(asking_value) = asking_value(self.harness) {
            self.approves_all_tools = match approvals {
                Some(approvals) => approvals.value == YOLO,
                // Flint answered every question of the sessions it stored before it kept this.
                None => self.restored_session.is_some(),
            };
            if self.approves_all_tools {
                for chosen in &mut options {
                    if chosen.value == asking_value {
                        chosen.value = YOLO.into();
                    }
                }
            }
        }
        self.options_to_restore = options;
    }

    /// What of the user's choices a session opened from this one takes
    /// along. Claude Code's and Codex's adapters start every session with
    /// their defaults, while their terminals go on with what was chosen. omp
    /// and Kiro store a session's model with it, and Kiro takes the old one's
    /// for a new session in `session/new`, except for its autopilot.
    fn choices_to_keep(&self, origin: SessionOrigin) -> Vec<KeptChoice> {
        let mut kept = self
            .options
            .iter()
            .filter(|option| match self.harness {
                Harness::ClaudeCode | Harness::Codex => true,
                Harness::Omp => {
                    origin == SessionOrigin::New || option.category == OptionCategory::Mode
                }
                Harness::KiroCli => option.id == super::kiro::AUTOPILOT_OPTION,
            })
            .map(|option| KeptChoice {
                option_id: option.id.clone(),
                category: option.category,
                value: match option.category {
                    OptionCategory::Model => self.chosen_model(),
                    OptionCategory::Mode | OptionCategory::Thinking | OptionCategory::Other => None,
                }
                .unwrap_or_else(|| option.current.clone()),
            })
            .collect::<Vec<_>>();
        kept.sort_by_key(|choice| match choice.category {
            OptionCategory::Model => 0,
            OptionCategory::Mode => 1,
            OptionCategory::Thinking | OptionCategory::Other => 2,
        });
        kept
    }

    /// Makes `choice` again, when the session offers it.
    fn keep_choice(&mut self, choice: KeptChoice, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let is_offered = self
            .options
            .iter()
            .find(|option| option.id == choice.option_id)?
            .choices
            .iter()
            .any(|offered| offered.value == choice.value);
        let runs_unoffered_model = self.harness == Harness::Omp
            && choice.category == OptionCategory::Model
            && !super::omp::is_offered_model(&choice.value);
        if !is_offered && !runs_unoffered_model {
            return None;
        }
        self.change_option(
            &choice.option_id,
            choice.value,
            Some("keeping the session's options"),
            cx,
        )
    }

    /// The session to go on with once its agent is gone, if it has a
    /// conversation the agent can load again.
    pub fn stored_session(&self) -> Option<PastSession> {
        match &self.session_id {
            Some(id) if self.has_conversation() && self.may_open_stored_sessions() => {
                Some(PastSession {
                    id: id.0.to_string().into(),
                    cwd: self.directory.clone(),
                    title: Some(self.title.clone()).filter(|title| title != UNTITLED),
                    updated_at: None,
                })
            }
            Some(id)
                if self
                    .restored_session
                    .as_ref()
                    .is_some_and(|restored| id.0.as_ref() == restored.id.as_ref()) =>
            {
                self.restored_session.clone()
            }
            Some(_) => None,
            None => self.restored_session.clone(),
        }
    }

    /// Whether the user wrote in the session, so that there is something to come back to.
    pub fn has_conversation(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry, ThreadEntry::User { .. }))
    }

    pub(crate) fn is_hibernated(&self) -> bool {
        self.hibernated
    }

    pub(crate) fn can_hibernate(&self) -> bool {
        self.status == ThreadStatus::Idle
            && !self.hibernated
            && self.loading.is_none()
            && self.turn.is_none()
            && self.opening_prompt.is_none()
            && self.joining_messages.is_empty()
            && self.queue.is_empty()
            && self.permissions.is_empty()
            && self.elicitations.is_empty()
            && self.pending_choices.is_empty()
            && self.omp.extension.deferred.is_empty()
            && !self.omp.in_terminal
            && self.omp.scheduling.scheduled.is_empty()
            && !(self.omp.scheduling.loop_enabled
                && !self.omp.scheduling.loop_paused
                && self.omp.scheduling.loop_prompt.is_some())
            && self.has_agent_command
            && self.session_id.is_some()
            && (self.features.load || self.features.resume)
            && self.connection.is_some()
            && !self.is_agent_gone()
            && !self.has_background_work()
            && !self.has_open_tools()
            && !self.has_running_jobs()
    }

    fn has_open_tools(&self) -> bool {
        let is_open = |status: schema::ToolCallStatus| {
            matches!(
                status,
                schema::ToolCallStatus::Pending | schema::ToolCallStatus::InProgress
            )
        };
        self.entries.iter().any(|entry| match entry {
            ThreadEntry::Tool(tool) => is_open(tool.status),
            _ => false,
        }) || self
            .children
            .iter()
            .any(|child| child.tools().any(|tool| is_open(tool.status)))
    }

    fn has_running_jobs(&self) -> bool {
        self.kiro
            .as_ref()
            .is_some_and(|kiro| kiro.jobs.iter().any(|job| job.status.as_ref() == "running"))
    }

    pub(crate) fn hibernate(&mut self) -> bool {
        if !self.can_hibernate() {
            return false;
        }
        self.connection = None;
        self._events = Task::ready(());
        self._turn = Task::ready(());
        self._quota_fetch = Task::ready(());
        self._quota_timer = Task::ready(());
        self._kiro_models_wait = Task::ready(());
        self.hibernated = true;
        true
    }

    fn reset_for_new_process(&mut self) {
        self.agent_commands.clear();
        if let Some(kiro) = self.kiro.as_mut() {
            kiro.reset_for_new_process();
        }
        self.note_kiro_prompts();
        self.merge_commands();
        self.sent_messages.clear();
        self.joining_messages.clear();
        self.pending_choices.clear();
        self.assistant_message_id = None;
        self.reported_message = None;
        self.echoed_message_id = None;
        self.quota_unsupported = false;
        self.omp.extension.deferred.clear();
        self.omp.extension.tree_loading = false;
        self.omp.extension.tree_error = None;
    }

    pub(crate) fn wake(&mut self, cx: &mut Context<Self>) {
        if !self.hibernated || !self.has_agent_command {
            return;
        }
        let Some(session_id) = self.session_id.clone() else {
            return;
        };
        self.show_held_kiro_text(cx);
        self.hibernated = false;
        self.reattaching = true;
        self.reset_for_new_process();
        self.session_is_new = false;
        self.restored_session = Some(PastSession {
            id: session_id.0.to_string().into(),
            cwd: self.directory.clone(),
            title: (self.title != UNTITLED).then(|| self.title.clone()),
            updated_at: None,
        });
        let chosen = self.chosen_options();
        self.restore_options(chosen);
        self.loading = Some(Loading::Restored);
        self.loading_id += 1;
        let command = self.agent_command.clone();
        self.start_stored(command, cx);
    }

    pub(crate) fn has_agent_title(&self) -> bool {
        !matches!(self.title_source, TitleSource::FirstMessage)
    }

    pub(crate) fn mark_agent_title(&mut self) {
        self.title_source = TitleSource::Agent;
    }

    pub(crate) fn last_user_message_is_rename(&self) -> bool {
        self.entries
            .iter()
            .rev()
            .find_map(|entry| match entry {
                ThreadEntry::User { text } => Some(text.as_ref()),
                ThreadEntry::Assistant { .. }
                | ThreadEntry::Thought { .. }
                | ThreadEntry::Tool(_)
                | ThreadEntry::Notice { .. }
                | ThreadEntry::TurnEnd(_)
                | ThreadEntry::Subagent(_) => None,
            })
            .is_some_and(|text| {
                super::kiro::parse_command(text)
                    .is_some_and(|(name, _)| matches!(name, "rename" | "title"))
            })
    }

    pub(crate) fn title_request_message(&self) -> Option<String> {
        if !self.session_is_new || self.title_asked {
            return None;
        }
        if matches!(
            self.title_source,
            TitleSource::User | TitleSource::Generated
        ) {
            return None;
        }
        let mut users = self.entries.iter().filter_map(|entry| match entry {
            ThreadEntry::User { text } => Some(text.as_ref()),
            ThreadEntry::Assistant { .. }
            | ThreadEntry::Thought { .. }
            | ThreadEntry::Tool(_)
            | ThreadEntry::Notice { .. }
            | ThreadEntry::TurnEnd(_)
            | ThreadEntry::Subagent(_) => None,
        });
        let text = users.next()?;
        if users.next().is_some() {
            return None;
        }
        let message = without_all_markers(text);
        let trimmed = message.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('/')
            || !trimmed.chars().any(char::is_alphanumeric)
        {
            return None;
        }
        Some(message)
    }

    pub(crate) fn generate_title(
        &mut self,
        harness: Harness,
        program: PathBuf,
        request: String,
        commands: Arc<dyn CommandRunner>,
        cx: &mut Context<Self>,
    ) {
        self.title_asked = true;
        let generated = session_titles::generate(harness, program, request, commands);
        self._title = cx.spawn(async move |this, cx| {
            let title = match generated.await {
                Ok(title) => title,
                Err(error) => {
                    log::info!("Could not name the session: {error:#}");
                    return;
                }
            };
            let Ok(renamed) = this.update(cx, |thread, cx| {
                if matches!(thread.title_source, TitleSource::User)
                    || thread.last_user_message_is_rename()
                {
                    return None;
                }
                let renamed = thread.rename_session(title, cx);
                thread.title_source = TitleSource::Generated;
                renamed
            }) else {
                return;
            };
            let Some(renamed) = renamed else {
                return;
            };
            if let Err(error) = renamed.await.context("naming the agent's session") {
                log::info!("Could not name the session: {error:#}");
            }
        });
    }

    /// Calls the session `title`, and tells the agent if it keeps titles. The task ends once the
    /// agent goes by it.
    pub fn rename_session(
        &mut self,
        title: SharedString,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        self.title = title.clone();
        self.title_source = TitleSource::User;
        cx.emit(ThreadEvent::TitleChanged);
        cx.notify();
        if self.loading.is_some() {
            return None;
        }
        let connection = self.connection.as_ref()?;
        let session_id = self.session_id()?.to_string();
        let (method, params) = if self.features.rename {
            let request = schema::SetSessionTitleRequest::new(session_id, title.to_string());
            (
                AGENT_METHOD_NAMES.session_set_title,
                serde_json::to_value(request).log_err()?,
            )
        } else if self
            .kiro
            .as_ref()
            .is_some_and(|kiro| kiro.offers(KIRO_RENAME_METHOD))
        {
            (
                KIRO_RENAME_METHOD,
                json!({"sessionId": session_id, "title": title.as_ref()}),
            )
        } else {
            return None;
        };
        let response = connection.request::<_, Value>(method, params);
        Some(cx.spawn(async move |this, cx| {
            let response = response.await?;
            if response.get("success").and_then(Value::as_bool) == Some(false) {
                let reason = response.get("message").and_then(Value::as_str);
                return Err(anyhow!("{}", reason.unwrap_or("The agent kept the title.")));
            }
            let stored = response
                .get("title")
                .and_then(Value::as_str)
                .filter(|stored| !stored.trim().is_empty());
            if let Some(stored) = stored.filter(|stored| title != *stored) {
                let stored = SharedString::from(stored.to_string());
                this.update(cx, |this, cx| {
                    if this.title == title {
                        this.title = stored;
                        cx.emit(ThreadEvent::TitleChanged);
                        cx.notify();
                    }
                })?;
            }
            Ok(())
        }))
    }

    /// Has this thread's agent delete one of its stored sessions, or `None` when it cannot. The
    /// agent answers only as long as the thread is there.
    pub fn delete_session(&self, session_id: &str) -> Option<LocalBoxFuture<'static, Result<()>>> {
        if !self.features.delete || self.is_agent_gone() {
            return None;
        }
        let connection = self.connection.as_ref()?;
        Some(Box::pin(request_delete(connection, session_id)))
    }

    /// Signs the agent in with `method`, then goes on with the session that
    /// failed for want of a login.
    pub fn sign_in(&mut self, method: SharedString, cx: &mut Context<Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.status == ThreadStatus::Starting {
            return;
        }
        let in_terminal = self
            .features
            .auth_methods
            .iter()
            .any(|sign_in| sign_in.id == method && sign_in.terminal_command.is_some());
        if in_terminal && self.harness == Harness::Omp {
            self.leave_session_for_restart();
        }
        if self.session_id.is_some() {
            if in_terminal {
                self.resume_after_sign_in(cx);
                return;
            }
            self.status = ThreadStatus::Starting;
            cx.emit(ThreadEvent::StatusChanged);
            cx.notify();
            self._turn = cx.spawn(async move |this, cx| {
                let result = connection
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.authenticate,
                        json!({"methodId": method.as_ref()}),
                    )
                    .await;
                this.update(cx, |this, cx| match result {
                    Ok(_) => this.resume_after_sign_in(cx),
                    Err(error) => {
                        this.status =
                            ThreadStatus::Failed(format!("{SIGN_IN_FAILED}: {error:#}").into());
                        cx.emit(ThreadEvent::StatusChanged);
                        cx.notify();
                    }
                })
                .ok();
            });
            return;
        }
        let loading = if self.restored_session.is_some() {
            Loading::Restored
        } else {
            Loading::First
        };
        self.begin_loading(loading, cx);
        if in_terminal {
            // The agent takes no `authenticate` for a sign-in that ran in the terminal. It is
            // started again, since without the login it may have said that it can do nothing.
            self.start_agent(cx);
            return;
        }
        self._turn = cx.spawn(async move |this, cx| {
            let opened = async {
                connection
                    .request::<_, Value>(
                        AGENT_METHOD_NAMES.authenticate,
                        json!({"methodId": method.as_ref()}),
                    )
                    .await?;
                this.update(cx, |this, cx| this.request_first_session(&connection, cx))?
                    .await
            }
            .await;
            Self::enter_first_session(
                this,
                opened,
                |error| format!("{SIGN_IN_FAILED}: {error:#}"),
                cx,
            )
            .await;
        });
    }

    /// Has omp opened again, because it looks for accounts when it starts. It
    /// loads the conversation if there is one, and the message that failed
    /// waits for it.
    fn leave_session_for_restart(&mut self) {
        let Some(session_id) = self.session_id.take() else {
            return;
        };
        let has_answers = self.entries.iter().any(|entry| {
            matches!(
                entry,
                ThreadEntry::Assistant { .. }
                    | ThreadEntry::Tool(_)
                    | ThreadEntry::Thought { .. }
                    | ThreadEntry::Subagent(_)
            )
        });
        if !has_answers {
            return;
        }
        self.restored_session = Some(PastSession {
            id: session_id.0.to_string().into(),
            cwd: self.directory.clone(),
            title: Some(self.title.clone()),
            updated_at: None,
        });
        self.session_is_new = false;
        if let Some(message) = self.opening_prompt.take() {
            self.queue.push_front(message);
            self.queue.resume();
        }
        drop(self.reset_transcript());
    }

    pub(super) fn stop_signing_in(&mut self, cx: &mut Context<Self>) {
        self._turn = Task::ready(());
        self.status = ThreadStatus::Failed(format!("{SIGN_IN_FAILED}: stopped").into());
        cx.emit(ThreadEvent::StatusChanged);
        cx.notify();
    }

    fn resume_after_sign_in(&mut self, cx: &mut Context<Self>) {
        self.status = ThreadStatus::Idle;
        cx.emit(ThreadEvent::StatusChanged);
        self.settle_status(cx);
        self.run_waiting_work(cx);
        cx.notify();
    }

    /// Whether the session failed because the agent is not signed in, and
    /// the agent offers a way to sign in.
    pub fn needs_sign_in(&self) -> bool {
        let ThreadStatus::Failed(reason) = &self.status else {
            return false;
        };
        self.connection.is_some() && !self.features.auth_methods.is_empty() && is_auth_error(reason)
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
        self.options_have_changed = true;
    }

    pub(super) fn close_session(&self, session_id: schema::SessionId, cx: &mut Context<Self>) {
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
        self.joining_messages.clear();
        self.followed_changes = Default::default();
        let user_images = self.entries.take_user_images();
        let user_image_numbers = self.entries.take_user_image_numbers();
        let attachments = self.entries.take_attachments();
        super::TranscriptState {
            entries: self.entries.take(),
            user_images,
            user_image_numbers,
            attachments,
            plan: std::mem::take(&mut self.plan),
            permissions: std::mem::take(&mut self.permissions),
            elicitations: std::mem::take(&mut self.elicitations),
            children: std::mem::take(&mut self.children),
            changed_files: std::mem::take(&mut self.changed_files),
            recorded_changes: std::mem::take(&mut self.recorded_changes),
            command_changes: std::mem::take(&mut self.command_changes),
            committed_edits: std::mem::take(&mut self.committed_edits),
            context: self.context.take(),
            context_percent: self.context_percent.take(),
            last_turn: self.last_turn.take(),
            last_turn_failed: std::mem::replace(&mut self.last_turn_failed, false),
            changed_file_sources: std::mem::take(&mut self.changed_file_sources),
            renamed_sources: std::mem::take(&mut self.renamed_sources),
            thoughts_may_be_open: std::mem::replace(&mut self.thoughts_may_be_open, false),
            streaming_text: self.streaming_text.take(),
            assistant_message_id: self.assistant_message_id.take(),
            reported_message: self.reported_message.take(),
            turn_credits: self.turn_credits.take(),
            kiro,
        }
    }

    pub(in crate::thread) fn restore_transcript(&mut self, state: super::TranscriptState) {
        self.entries.replace(state.entries);
        self.entries.replace_user_images(state.user_images);
        self.entries
            .replace_user_image_numbers(state.user_image_numbers);
        self.entries.replace_attachments(state.attachments);
        self.plan = state.plan;
        self.permissions = state.permissions;
        self.elicitations = state.elicitations;
        self.children = state.children;
        self.changed_files = state.changed_files;
        self.recorded_changes = state.recorded_changes;
        self.command_changes = state.command_changes;
        self.committed_edits = state.committed_edits;
        self.followed_changes = Default::default();
        self.context = state.context;
        self.context_percent = state.context_percent;
        self.last_turn = state.last_turn;
        self.last_turn_failed = state.last_turn_failed;
        self.changed_file_sources = state.changed_file_sources;
        self.renamed_sources = state.renamed_sources;
        self.thoughts_may_be_open = state.thoughts_may_be_open;
        self.streaming_text = state.streaming_text;
        self.assistant_message_id = state.assistant_message_id;
        self.reported_message = state.reported_message;
        self.turn_credits = state.turn_credits;
        if let (Some(kiro), Some(snapshot)) = (self.kiro.as_mut(), state.kiro) {
            kiro.restore_session(snapshot);
        }
    }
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
        // omp without an account, which it reports as an internal error.
        || reason.contains("use /login, set an api key")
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
        assert!(is_auth_error(
            "session/prompt failed: Internal error: No model selected.\n\nUse /login, set an API key \
             environment variable, or create /home/dev/.omp/agent/agent.db\n\nThen use /model to \
             select a model. (-32603)"
        ));
        assert!(!is_auth_error("No model selected."));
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
            AgentFeatures {
                quota: Some(false),
                ..AgentFeatures::default()
            }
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

    struct TitleCommands(Result<String, String>);

    #[async_trait::async_trait]
    impl CommandRunner for TitleCommands {
        async fn run(&self, _: &str, _: &[&str], _: std::time::Duration) -> Result<String> {
            self.0.clone().map_err(anyhow::Error::msg)
        }
    }

    fn thread_with_message(
        cx: &mut gpui::TestAppContext,
        prompt: &str,
    ) -> (
        Arc<crate::acp::tests::FakeLauncher>,
        gpui::Entity<AgentThread>,
    ) {
        let launcher = crate::thread::omp::tests::omp_agent(|message, agent| {
            match message.get("method").and_then(Value::as_str) {
                Some("session/prompt") => {
                    agent.respond(&message["id"], json!({"stopReason": "end_turn"}));
                }
                Some("session/set_title") => {
                    agent.respond(&message["id"], json!({"title": message["params"]["title"]}));
                }
                _ => {}
            }
        });
        let thread = crate::thread::omp::tests::start_omp(&launcher, cx);
        thread.update(cx, |thread, cx| thread.send(prompt.to_string(), cx));
        cx.run_until_parked();
        (launcher, thread)
    }

    #[gpui::test]
    async fn a_generated_title_names_the_thread_once_and_survives_the_agents_own(
        cx: &mut gpui::TestAppContext,
    ) {
        let (launcher, thread) = thread_with_message(cx, "fix the build");
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.title.as_ref(), "fix the build");
        });
        let request = thread
            .read_with(cx, |thread, _| thread.title_request_message())
            .expect("the first message asks for a title");
        assert_eq!(request, "fix the build");
        thread.update(cx, |thread, cx| {
            thread.generate_title(
                Harness::Omp,
                PathBuf::from("omp"),
                request,
                Arc::new(TitleCommands(Ok("🚀 Fix the build.\n".into()))),
                cx,
            );
        });
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.title.as_ref(), "Fix the build");
            assert_eq!(thread.title_source, TitleSource::Generated);
            assert!(thread.has_agent_title());
            assert_eq!(thread.title_request_message(), None);
        });

        let session = crate::thread::omp::tests::session_id();
        launcher.agent().update(
            &session,
            json!({"sessionUpdate": "session_info_update", "title": "Сборка исправлена"}),
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.title.as_ref(), "Fix the build");
            assert_eq!(thread.title_source, TitleSource::Generated);
        });

        thread.update(cx, |thread, cx| {
            thread.send("/rename Build fixed".into(), cx)
        });
        cx.run_until_parked();
        launcher.agent().update(
            &session,
            json!({"sessionUpdate": "session_info_update", "title": "Build fixed"}),
        );
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.title.as_ref(), "Build fixed");
        });
    }

    #[gpui::test]
    async fn a_title_is_not_asked_for_twice_named_or_commanded(cx: &mut gpui::TestAppContext) {
        let (_launcher, thread) = thread_with_message(cx, "fix the build");
        let request = thread
            .read_with(cx, |thread, _| thread.title_request_message())
            .expect("the first message asks");
        thread.update(cx, |thread, cx| {
            thread.generate_title(
                Harness::Omp,
                PathBuf::from("omp"),
                request,
                Arc::new(TitleCommands(Err("not installed".into()))),
                cx,
            );
        });
        cx.run_until_parked();
        thread.read_with(cx, |thread, _| {
            assert_eq!(thread.title.as_ref(), "fix the build");
            assert_eq!(thread.title_request_message(), None);
        });

        let (_launcher, named) = thread_with_message(cx, "fix the build");
        named.update(cx, |thread, cx| {
            thread.rename_session("My build".into(), cx);
        });
        named.read_with(cx, |thread, _| {
            assert_eq!(thread.title_request_message(), None);
        });

        let (_launcher, commanded) = thread_with_message(cx, "/rename Build");
        commanded.read_with(cx, |thread, _| {
            assert_eq!(thread.title_request_message(), None);
        });

        let (_launcher, pictures) = thread_with_message(cx, "[Image #1] ");
        pictures.read_with(cx, |thread, _| {
            assert_eq!(thread.title_request_message(), None);
        });
    }
}
