//! The subagents Claude Code and Codex run as child sessions, as ACP's
//! subagents RFD describes them: `subagent_update` announces a child on its
//! parent, `session_message` carries the task and the answer between them, and
//! the child's own updates carry its session id.

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use agent_client_protocol_schema::v1::AGENT_METHOD_NAMES;
use agent_client_protocol_schema::{
    MaybeUndefined,
    v1::{self as schema, SessionUpdate},
};
use gpui::{Context, SharedString};
use serde_json::Value;
use util::ResultExt as _;

use super::{
    AgentThread, PendingPermission, ToolEntry, new_tool, text_of, tool_from_call, update_tool,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildState {
    Running,
    /// Waiting on the user, such as for a permission.
    NeedsInput,
    Idle,
    /// The agent lost track of it, as after `/clear` in Claude Code.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChildEntry {
    Message(String),
    Thought(String),
    Tool(ToolEntry),
    /// A subagent this child started.
    Child(SharedString),
    /// A message another session sent the child after its task.
    Received(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChildSession {
    pub id: SharedString,
    pub parent: SharedString,
    /// The parent's name for it, such as the task's description.
    pub title: Option<SharedString>,
    /// Its role, such as Claude Code's `general-purpose`.
    pub description: Option<SharedString>,
    pub state: ChildState,
    /// Why it went idle last, such as `end_turn` or `cancelled`.
    pub stop_reason: Option<SharedString>,
    pub error: Option<SharedString>,
    pub cwd: Option<PathBuf>,
    pub can_cancel: bool,
    /// What its parent asked of it.
    pub task: Option<String>,
    /// What it reported back to its parent.
    pub answer: Option<String>,
    pub entries: Vec<ChildEntry>,
    pub started: Instant,
    pub duration: Option<Duration>,
}

impl ChildSession {
    fn new(id: SharedString, parent: SharedString) -> Self {
        Self {
            id,
            parent,
            title: None,
            description: None,
            state: ChildState::Running,
            stop_reason: None,
            error: None,
            cwd: None,
            can_cancel: false,
            task: None,
            answer: None,
            entries: Vec::new(),
            started: Instant::now(),
            duration: None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, ChildState::Running | ChildState::NeedsInput)
    }

    pub fn failed(&self) -> bool {
        self.state == ChildState::Idle && self.stop_reason.as_deref() == Some("error")
    }

    pub fn cancelled(&self) -> bool {
        self.state == ChildState::Idle && self.stop_reason.as_deref() == Some("cancelled")
    }

    /// The label Claude Code puts on a subagent: its title, else its role.
    pub fn label(&self) -> SharedString {
        self.title
            .clone()
            .or_else(|| self.description.clone())
            .unwrap_or_else(|| "Subagent".into())
    }

    pub fn tools(&self) -> impl Iterator<Item = &ToolEntry> {
        self.entries.iter().filter_map(|entry| match entry {
            ChildEntry::Tool(tool) => Some(tool),
            _ => None,
        })
    }

    pub fn tool_count(&self) -> usize {
        self.tools().count()
    }

    fn tool_mut(&mut self, id: &str) -> Option<&mut ToolEntry> {
        self.entries.iter_mut().find_map(|entry| match entry {
            ChildEntry::Tool(tool) if tool.id == id => Some(tool),
            _ => None,
        })
    }

    fn apply_state(&mut self, state: &schema::StateUpdate) {
        let state = serde_json::to_value(state).unwrap_or(Value::Null);
        let text = |key: &str| {
            state
                .get(key)
                .and_then(|value| {
                    value
                        .as_str()
                        .or_else(|| value.get("message").and_then(Value::as_str))
                })
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| SharedString::from(text.to_string()))
        };
        let was_running = self.is_running();
        self.state = match state.get("state").and_then(Value::as_str) {
            Some("running") => ChildState::Running,
            Some("requires_action") => ChildState::NeedsInput,
            Some("idle") => ChildState::Idle,
            _ => ChildState::Unknown,
        };
        match self.state {
            ChildState::Idle => {
                self.stop_reason = text("stopReason");
                self.error = text("error");
                if was_running {
                    self.duration = Some(self.started.elapsed());
                }
                self.can_cancel = false;
            }
            ChildState::Running if !was_running => {
                self.started = Instant::now();
                self.duration = None;
                self.stop_reason = None;
                self.error = None;
            }
            ChildState::Unknown => self.can_cancel = false,
            _ => {}
        }
    }
}

/// Every child session of a thread, whichever session started it.
#[derive(Debug, Default)]
pub struct ChildSessions {
    sessions: Vec<ChildSession>,
    seen_messages: HashSet<String>,
}

impl ChildSessions {
    pub fn get(&self, id: &str) -> Option<&ChildSession> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut ChildSession> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ChildSession> {
        self.sessions.iter()
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
        self.seen_messages.clear();
    }

    pub fn any_running(&self) -> bool {
        self.sessions.iter().any(ChildSession::is_running)
    }

    /// Takes a `subagent_update` that `parent` sent. Returns whether it named
    /// a child that was not known yet.
    pub fn announce(&mut self, parent: &str, update: schema::SubagentUpdate) -> bool {
        let id: SharedString = update.session_id.0.to_string().into();
        let is_new = !self.contains(&id);
        if is_new {
            self.sessions
                .push(ChildSession::new(id.clone(), parent.to_string().into()));
            if let Some(parent) = self.get_mut(parent) {
                parent.entries.push(ChildEntry::Child(id.clone()));
            }
        }
        let Some(child) = self.get_mut(&id) else {
            return false;
        };
        match update.title {
            MaybeUndefined::Value(title) if !title.trim().is_empty() => {
                child.title = Some(title.into())
            }
            MaybeUndefined::Null => child.title = None,
            _ => {}
        }
        match update.description {
            MaybeUndefined::Value(description) if !description.trim().is_empty() => {
                child.description = Some(description.into())
            }
            MaybeUndefined::Null => child.description = None,
            _ => {}
        }
        match update.cwd {
            MaybeUndefined::Value(cwd) => child.cwd = Some(cwd),
            MaybeUndefined::Null => child.cwd = None,
            MaybeUndefined::Undefined => {}
        }
        match update.capabilities {
            MaybeUndefined::Value(capabilities) => child.can_cancel = capabilities.cancel.is_some(),
            MaybeUndefined::Null => child.can_cancel = false,
            MaybeUndefined::Undefined => {}
        }
        if let MaybeUndefined::Value(state) = &update.state {
            child.apply_state(state);
        }
        is_new
    }

    /// Takes a `session_message` reported on `session`: the task a parent
    /// sent, or the answer a child sent back. Returns whether it belonged to
    /// a child; a message to or from a session that is no known child stays
    /// with the caller.
    pub fn message(&mut self, session: &str, message: &schema::SessionMessage) -> bool {
        let text = match &message.content {
            MaybeUndefined::Value(content) => content
                .iter()
                .filter_map(text_of)
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        let id_of = |id: &MaybeUndefined<schema::SessionId>| match id {
            MaybeUndefined::Value(id) => Some(id.0.to_string()),
            _ => None,
        };
        // Both ends report the same message, each under its own id and
        // naming the other's.
        let linked_ids = [
            Some(message.message_id.0.to_string()),
            match &message.sender_message_id {
                MaybeUndefined::Value(id) => Some(id.0.to_string()),
                _ => None,
            },
            match &message.recipient_message_id {
                MaybeUndefined::Value(id) => Some(id.0.to_string()),
                _ => None,
            },
        ];
        let sender = id_of(&message.sender_session_id).unwrap_or_else(|| session.to_string());
        let recipient = id_of(&message.recipient_session_id);
        let to_child = recipient
            .as_deref()
            .and_then(|recipient| self.get(recipient))
            .is_some_and(|child| child.parent == sender);
        let from_child = self.get(&sender).is_some_and(|child| {
            recipient
                .as_deref()
                .is_none_or(|recipient| child.parent == recipient)
        });
        if !to_child && !from_child && !self.contains(session) {
            return false;
        }
        if linked_ids
            .iter()
            .flatten()
            .any(|id| self.seen_messages.contains(id))
        {
            return true;
        }
        self.seen_messages.extend(linked_ids.into_iter().flatten());
        if to_child {
            if let Some(child) = recipient.as_deref().and_then(|id| self.get_mut(id)) {
                set_or_receive(child, text);
            }
        } else if from_child {
            if let Some(child) = self.get_mut(&sender)
                && !text.is_empty()
            {
                child.answer = Some(text);
            }
        } else if let Some(child) = self.get_mut(session) {
            set_or_receive(child, text);
        }
        true
    }

    /// Takes an update of the child `session`. Returns false when no child
    /// has that id.
    pub fn apply(&mut self, session: &str, update: SessionUpdate) -> bool {
        if let SessionUpdate::SubagentUpdate(announcement) = update {
            if !self.contains(session) {
                return false;
            }
            self.announce(session, announcement);
            return true;
        }
        if let SessionUpdate::SessionMessage(message) = &update {
            return self.message(session, message);
        }
        let Some(child) = self.get_mut(session) else {
            return false;
        };
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match child.entries.last_mut() {
                        Some(ChildEntry::Message(message)) => message.push_str(&text),
                        _ => child.entries.push(ChildEntry::Message(text)),
                    }
                }
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                if let Some(text) = text_of(&chunk.content) {
                    match child.entries.last_mut() {
                        Some(ChildEntry::Thought(thought)) => thought.push_str(&text),
                        _ => child.entries.push(ChildEntry::Thought(text)),
                    }
                }
            }
            SessionUpdate::ToolCall(tool_call) => {
                let id = tool_call.tool_call_id.0.to_string();
                let entry = tool_from_call(tool_call, child.tool_mut(&id).map(|tool| &*tool));
                match child.tool_mut(&id) {
                    Some(existing) => *existing = entry,
                    None => child.entries.push(ChildEntry::Tool(entry)),
                }
            }
            SessionUpdate::ToolCallUpdate(update) => apply_tool_update(child, &update),
            SessionUpdate::SessionInfoUpdate(info) => {
                if let MaybeUndefined::Value(title) = info.title
                    && !title.trim().is_empty()
                {
                    child.title = Some(title.into());
                }
            }
            _ => {}
        }
        true
    }

    /// Applies a tool update a child's permission request carries.
    pub fn apply_tool_update(&mut self, session: &str, update: &schema::ToolCallUpdate) -> bool {
        let Some(child) = self.get_mut(session) else {
            return false;
        };
        apply_tool_update(child, update);
        true
    }

    /// Ends what still runs when the agent stops: nothing will report it.
    pub fn stop_all(&mut self) {
        for child in &mut self.sessions {
            if child.is_running() {
                child.state = ChildState::Unknown;
                child.can_cancel = false;
            }
        }
    }
}

fn set_or_receive(child: &mut ChildSession, text: String) {
    if text.is_empty() {
        return;
    }
    if child.task.is_none() {
        child.task = Some(text);
    } else if child.task.as_deref() != Some(text.as_str()) {
        child.entries.push(ChildEntry::Received(text));
    }
}

fn apply_tool_update(child: &mut ChildSession, update: &schema::ToolCallUpdate) {
    let id = update.tool_call_id.0.to_string();
    match child.tool_mut(&id) {
        Some(tool) => update_tool(tool, update),
        None => {
            let mut tool = new_tool(update);
            update_tool(&mut tool, update);
            child.entries.push(ChildEntry::Tool(tool));
        }
    }
}

impl AgentThread {
    /// The tool a permission is asked for, in the session that asks.
    pub fn permission_tool(&self, permission: &PendingPermission) -> Option<&ToolEntry> {
        match &permission.child_session {
            Some(child) => self
                .children
                .get(child)?
                .tools()
                .find(|tool| tool.id == permission.tool_call_id),
            None => self.tool(&permission.tool_call_id),
        }
    }

    /// Stops one subagent and leaves the rest of the turn running, as the
    /// RFD's `session/cancel` on a child session does.
    pub fn cancel_child(&mut self, session_id: &str, cx: &mut Context<Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if !self
            .children
            .get(session_id)
            .is_some_and(|child| child.can_cancel && child.is_running())
        {
            return;
        }
        let child_permissions = self
            .permissions
            .iter()
            .filter(|permission| permission.child_session.as_deref() == Some(session_id))
            .map(|permission| permission.request_id.clone())
            .collect::<Vec<_>>();
        for request_id in child_permissions {
            self.answer_permission(&request_id, None, cx);
        }
        connection
            .notify(
                AGENT_METHOD_NAMES.session_cancel,
                schema::CancelNotification::new(schema::SessionId::new(session_id.to_string())),
            )
            .log_err();
        cx.notify();
    }
}
